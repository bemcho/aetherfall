//! Shapes that are not a square wall. What decides a climb is whether each
//! hand finds a hold, the body has room and there is a place to stand.
//! Behind a bar the walker comes down to the floor there.
use super::{
    super::super::climb::{ClimbRefusal, take_refusals},
    grab::{held, next},
    *,
};

/// How far the made blocks go back from their front face.
const BACK: f32 = 3.;

/// A face `past` metres behind the front plane at each height, from x0 to x1.
fn extruded(profile: &[(f32, f32)], x0: f32, x1: f32) -> Vec<Face> {
    profile
        .windows(2)
        .flat_map(|ends| {
            let [(da, ya), (db, yb)] = [ends[0], ends[1]];
            let [za, zb] = [da, db].map(|past| -(FRONT + past));
            quad(
                Vec3::new(x0, ya, za),
                Vec3::new(x1, ya, za),
                Vec3::new(x1, yb, zb),
                Vec3::new(x0, yb, zb),
            )
        })
        .collect()
}

// A narrow cap just in front of a wall. Both palms can shift sideways to
// stay on the caps, even if the wall behind them would foul the forearms.
#[test]
fn grip_fit_keeps_a_narrow_strip_in_front_of_a_level_wall() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(
        &[(0., 0.), (0., 1.6), (0.10, 1.6), (0.10, 2.3), (BACK, 2.3)],
        -4.,
        4.,
    ));
    for (left, right) in [(-0.25, -0.17), (0.17, 0.25)] {
        faces.extend(extruded(&[(0., 1.6), (0., 2.3), (0.10, 2.3)], left, right));
        for x in [left, right] {
            faces.extend(upright((x, -FRONT), (x, -FRONT - 0.10), 1.6, 2.3));
        }
    }
    climbs_from_the_front(&stone(&faces), 2.3);
}

fn block(profile: &[(f32, f32)]) -> Stone {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(profile, -4., 4.));
    stone(&faces)
}

/// Blocks side by side, each from its x to the next, with a top of its own.
fn stepped(tops: &[(f32, f32)], last_x: f32) -> Stone {
    let mut faces = floor(0., -5., FRONT).to_vec();
    let ends = tops.iter().skip(1).map(|&(x, _)| x).chain([last_x]);
    for (&(x0, top), x1) in tops.iter().zip(ends) {
        faces.extend(extruded(&[(0., 0.), (0., top), (BACK, top)], x0, x1));
    }
    for step in tops.windows(2) {
        let [(_, low), (x, high)] = [step[0], step[1]];
        faces.extend(upright((x, -FRONT), (x, -FRONT - BACK), low, high));
    }
    stone(&faces)
}

/// A wall between two points of the ground, `(x, z)`.
fn upright(a: (f32, f32), b: (f32, f32), low: f32, high: f32) -> [Face; 2] {
    quad(
        Vec3::new(a.0, low, a.1),
        Vec3::new(b.0, low, b.1),
        Vec3::new(b.0, high, b.1),
        Vec3::new(a.0, high, a.1),
    )
}

fn level(y: f32, (x0, x1): (f32, f32), (z0, z1): (f32, f32)) -> [Face; 2] {
    quad(
        Vec3::new(x0, y, z0),
        Vec3::new(x1, y, z0),
        Vec3::new(x1, y, z1),
        Vec3::new(x0, y, z1),
    )
}

fn jump_from(on: &Stone, feet: Vec3, facing: f32) -> Walker {
    let mut w = ready();
    w.balance.ready = true;
    w.feet = feet;
    w.facing = facing;
    for i in 0..60 {
        let keys = Steering {
            jumps: i == 0,
            ..default()
        };
        next(&mut w, on, keys, 1. / 60.);
    }
    w
}

/// Jumps from a short way in front of a block, and pulls up if the hands held.
fn climbs(on: &Stone, feet: Vec3, facing: f32) -> Walker {
    let mut w = jump_from(on, feet, facing);
    let notes = take_refusals();
    assert!(held(&w), "no hold at {w:?}: {notes:?}");
    next(&mut w, on, Steering::default(), 1. / 60.);
    let up = Steering {
        forward: 1.,
        ..default()
    };
    next(&mut w, on, up, 1. / 60.);
    assert!(!held(&w), "W does not pull: {:?}", take_refusals());
    for _ in 0..240 {
        next(&mut w, on, Steering::default(), 1. / 60.);
        assert!(on.is_clear(w.feet, WalkRules::in_metres().body()), "{w:?}");
        if w.posture == Posture::Standing {
            return w;
        }
    }
    panic!("never stood: {w:?}");
}

const SHORT_OF_THE_FACE: Vec3 = Vec3::new(0., 0., -0.44);

fn climbs_from_the_front(on: &Stone, top: f32) {
    let w = climbs(on, SHORT_OF_THE_FACE, 0.);
    assert!(
        (w.feet.y - top).abs() < 0.03 && w.feet.z < -1.4,
        "expected to stand {top} up: {w:?}"
    );
}

fn isolated_holds(strips: &[(f32, f32, f32, f32)]) -> Vec<Face> {
    let mut faces = floor(0., -5., BACK).to_vec();
    for &(left, right, recess, height) in strips {
        faces.extend(extruded(
            &[(recess, 0.), (recess, height), (0.42, height)],
            left,
            right,
        ));
    }
    faces
}

fn grip_stones(strips: &[(f32, f32, f32, f32)]) -> Vec<Face> {
    let mut faces = isolated_holds(strips);
    faces.extend(extruded(&[(0.42, 0.), (0.42, 2.2), (BACK, 2.2)], -4., 4.));
    faces
}

#[test]
fn grip_fit_an_aimed_jump_can_take_the_next_wall_through_an_open_gap() {
    let on = stone(&grip_stones(&[
        (-0.96, -0.79, 0., 2.2),
        (0.79, 0.96, 0., 2.2),
    ]));
    let w = climbs(&on, SHORT_OF_THE_FACE, 0.);
    assert!(-w.feet.z > FRONT + 0.42 && (w.feet.y - 2.2).abs() < 0.01);
}

#[test]
fn grip_fit_takes_two_narrow_posts_between_probe_steps() {
    for shift in [0., -0.005, 0.005, -0.010, 0.010] {
        let inner = 0.17 + shift;
        let outer = inner + 0.08;
        let on = stone(&isolated_holds(&[
            (-outer, -inner, 0., 2.2),
            (-0.135, 0.135, 0., 1.5),
            (inner, outer, 0., 2.2),
        ]));
        goes_over(&on, 0.42);
    }
}

#[test]
fn grip_fit_passes_over_a_low_hold_for_a_reachable_pair() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(&[(0., 0.), (0., 2.2), (BACK, 2.2)], -0.16, 4.));
    faces.extend(extruded(
        &[(0., 0.), (0., 1.2), (0.32, 1.2), (0.32, 2.2), (BACK, 2.2)],
        -4.,
        -0.16,
    ));
    faces.extend(upright((-0.16, -FRONT), (-0.16, -FRONT - 0.32), 1.2, 2.2));
    climbs_from_the_front(&stone(&faces), 2.2);
}

#[test]
fn grip_fit_one_glove_cannot_carry_two_hands() {
    // The ground behind is open. The only possible catch is a single
    // 10 cm post, too narrow to seat two 7 cm palms side by side.
    let on = stone(&isolated_holds(&[(-0.05, 0.05, 0., 2.2)]));
    let w = jump_from(&on, SHORT_OF_THE_FACE, 0.);
    assert_eq!(w.posture, Posture::Standing);
    assert!(w.feet.y.abs() < 0.01 && -w.feet.z < FRONT);
}

#[test]
fn grip_fit_brings_both_hands_inside_the_shoulders() {
    let faces = grip_stones(&[(-0.13, 0.13, 0., 2.2)]);
    climbs_from_the_front(&stone(&faces), 2.2);
}

#[test]
fn grip_fit_spreads_the_hands_across_a_gap() {
    let faces = grip_stones(&[(-0.46, -0.28, 0., 2.2), (0.29, 0.47, 0., 2.2)]);
    climbs_from_the_front(&stone(&faces), 2.2);
}

#[test]
fn grip_fit_each_arm_has_its_own_width_depth_and_height() {
    let faces = grip_stones(&[(-0.14, 0., 0., 2.2), (0.28, 0.46, 0.055, 2.13)]);
    climbs_from_the_front(&stone(&faces), 2.2);
}

#[test]
fn grip_fit_refuses_one_hand_unreachable_pairs_and_a_blocked_pull() {
    let mut roof = grip_stones(&[(-0.13, 0.13, 0., 2.2)]);
    roof.extend(floor(3.55, -0.5, BACK));
    for faces in [
        isolated_holds(&[(-0.45, -0.29, 0., 2.2)]),
        isolated_holds(&[(-0.96, -0.79, 0., 2.2), (0.79, 0.96, 0., 2.2)]),
        isolated_holds(&[(-0.13, 0.13, 0., 2.95)]),
        roof,
    ] {
        let w = jump_from(&stone(&faces), SHORT_OF_THE_FACE, 0.);
        assert_eq!(w.posture, Posture::Standing, "{w:?}");
        assert!(w.feet.y.abs() < 0.01 && -w.feet.z < FRONT);
    }
}

#[test]
fn grip_fit_hooks_a_steep_back_bevel_with_a_level_landing() {
    let on = block(&[(0., 0.), (0., 2.34), (0.24, 2.04), (BACK, 2.04)]);
    climbs_from_the_front(&on, 2.04);
}

#[test]
fn grip_fit_clears_a_reachable_crest_above_the_hands() {
    let on = block(&[
        (0., 0.),
        (0., 2.10),
        (0.22, 2.10),
        (0.82, 2.56),
        (BACK, 2.56),
    ]);
    let w = climbs(&on, SHORT_OF_THE_FACE, 0.);
    assert!(
        (w.feet.y - 2.56).abs() < 0.01 && -w.feet.z >= FRONT + 0.82,
        "{w:?}"
    );
    for side in [-0.14, 0.14] {
        let sole = w.feet + Vec3::X * side;
        let (height, normal) = on.floor(sole, 0.01, 0.01).unwrap();
        assert!((height - 2.56).abs() < 0.01 && normal.y > 0.99);
    }
}

#[test]
fn grip_fit_refuses_a_second_wall_with_no_room_for_the_feet() {
    let on = block(&[(0., 0.), (0., 2.10), (0.23, 2.10), (0.23, 4.1), (BACK, 4.1)]);
    let w = jump_from(&on, SHORT_OF_THE_FACE, 0.);
    assert_eq!(w.posture, Posture::Standing);
    assert!(w.feet.y.abs() < 0.01);
}

#[test]
fn independent_reach_takes_a_rounded_lip_with_a_supported_top() {
    let on = block(&[
        (0., 0.),
        (0., 2.10),
        (0.04, 2.20),
        (0.12, 2.26),
        (0.24, 2.28),
        (BACK, 2.28),
    ]);
    climbs_from_the_front(&on, 2.28);
}

#[test]
fn independent_reach_takes_a_rising_lip_with_room_above() {
    let on = block(&[(0., 0.), (0., 2.15), (0.50, 2.44), (BACK, 2.44)]);
    climbs_from_the_front(&on, 2.44);
}

#[test]
fn a_steep_smooth_top_holds_nothing() {
    let on = block(&[(0., 0.), (0., 2.15), (1.2, 4.23), (BACK, 4.23)]);
    refuses(&on, |why| matches!(why, ClimbRefusal::SlopedTop { .. }));
}

#[test]
fn each_hand_rests_at_its_own_height_on_an_uneven_top() {
    let on = stepped(&[(-4., 2.10), (-0.10, 2.27)], 4.);
    climbs_from_the_front(&on, 2.27);
}

#[test]
fn the_side_of_a_stair_is_climbed_onto_its_middle_tread() {
    let on = stepped(&[(-4., 2.10), (-0.10, 2.27), (0.35, 2.44)], 4.);
    climbs_from_the_front(&on, 2.27);
}

#[test]
fn independent_reach_still_needs_two_boot_spots_after_the_pull() {
    let on = stepped(&[(-4., 1.90), (-0.10, 2.25)], 4.);
    refuses(&on, |why| matches!(why, ClimbRefusal::NoBootSpot { .. }));
}

#[test]
fn independent_reach_allows_a_bent_elbow_beside_a_straight_arm() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(&[(0., 0.), (0., 2.25), (BACK, 2.25)], 0., 4.));
    faces.extend(extruded(
        &[
            (0., 0.),
            (0., 1.90),
            (0.32, 1.90),
            (0.32, 2.25),
            (BACK, 2.25),
        ],
        -4.,
        0.,
    ));
    climbs_from_the_front(&stone(&faces), 2.25);
}

#[test]
fn independent_reach_requires_a_shared_body_position() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(&[(0., 0.), (0., 2.40), (BACK, 2.40)], 0., 4.));
    faces.extend(extruded(
        &[
            (0., 0.),
            (0., 1.20),
            (0.32, 1.20),
            (0.32, 2.40),
            (BACK, 2.40),
        ],
        -4.,
        0.,
    ));
    let w = jump_from(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    assert_eq!(w.posture, Posture::Standing);
}

/// The two soles need not lie in the plane of the higher palm. Check
/// drainage in both directions and neighbouring stones of unequal height.
#[test]
fn climb_finish_stays_on_sloping_and_staggered_copings() {
    for depth in [0.50, 0.70] {
        let pitched = block(&[
            (0., 0.),
            (0., 2.2),
            (depth, 2.2 - depth * 5_f32.to_radians().tan()),
            (depth, 0.),
            (BACK, 0.),
        ]);
        let across = |split: f32| {
            let mut faces = floor(0., -5., BACK).to_vec();
            for half in [-1_f32, 1.] {
                let profile = [(0., 0.), (0., 2.2), (depth, 2.2), (depth, 0.)];
                let mut strip = extruded(&profile, half.min(0.), half.max(0.));
                for p in strip.iter_mut().flatten().filter(|p| p.y > 0.) {
                    p.y += if split == 0. {
                        p.x * 0.30
                    } else {
                        half * split * 0.5
                    };
                }
                faces.extend(strip);
            }
            if split > 0. {
                faces.extend(upright(
                    (0., -FRONT),
                    (0., -FRONT - depth),
                    2.2 - split * 0.5,
                    2.2 + split * 0.5,
                ));
            }
            stone(&faces)
        };
        for on in [pitched, across(0.), across(0.013), across(0.020)] {
            let w = climbs(&on, SHORT_OF_THE_FACE, 0.);
            let past = -w.feet.z - FRONT;
            assert!(
                w.feet.y > 2.1 && past >= 0.09 && past + 0.20 <= depth,
                "{depth} m: {w:?}"
            );
        }
    }
}

fn check_uphill_finish(depth: f32, degrees: f32) {
    let far = 2.2 + depth * degrees.to_radians().tan();
    let on = block(&[(0., 0.), (0., 2.2), (depth, far), (depth, 0.), (BACK, 0.)]);
    let w = climbs(&on, SHORT_OF_THE_FACE, 0.);
    let past = -w.feet.z - FRONT;
    assert!(
        w.feet.y > 2.1 && past >= 0.09 && past + 0.20 <= depth,
        "{depth} m at {degrees} degrees: {w:?}"
    );
}

#[test]
fn climb_finish_uphill_with_a_drop_beyond_the_toes() {
    check_uphill_finish(0.55, 5.);
}

#[test]
fn climb_finish_uphill_on_a_shorter_steeper_top() {
    check_uphill_finish(0.50, 8.);
}

#[test]
fn climb_finish_uphill_at_15_degrees() {
    check_uphill_finish(0.55, 15.);
}

#[test]
fn climb_finish_uphill_at_20_degrees() {
    check_uphill_finish(0.55, 20.);
}

#[test]
fn climb_finish_uphill_at_30_degrees() {
    check_uphill_finish(0.55, 30.);
}

/// A shut panel rules out the stride of the walk clip. The boots and
/// torso still fit on this sill. Moving the panel closer removes that room.
#[test]
fn independent_reach_needs_real_room_on_a_sill() {
    let sill = |depth: f32| block(&[(0., 0.), (0., 1.94), (depth, 1.94), (depth, 5.), (BACK, 5.)]);
    let w = climbs(&sill(0.38), SHORT_OF_THE_FACE, 0.);
    assert!((w.feet.y - 1.94).abs() < 0.01);
    assert!((0.0..0.081).contains(&(-w.feet.z - FRONT)), "{w:?}");
    let w = jump_from(&sill(0.23), SHORT_OF_THE_FACE, 0.);
    assert_eq!(w.posture, Posture::Standing);
}

/// An open door admits the walking capsule, but one hand would catch
/// the projecting stone frame on a full stride. Either jamb can be near.
#[test]
fn a_pull_beside_an_open_door_finishes_on_the_sill() {
    for sign in [-1., 1.] {
        let mut faces = floor(0., -5., FRONT).to_vec();
        faces.extend(extruded(&[(0., 0.), (0., 1.94), (BACK, 1.94)], -4., 4.));
        let front = -FRONT - 0.16;
        faces.extend(upright((sign * 0.40, front), (sign * 2., front), 1.94, 5.));
        let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
        assert!((w.feet.y - 1.94).abs() < 0.01);
        assert!((0.0..0.16).contains(&(-w.feet.z - FRONT)), "{w:?}");
    }
}

#[test]
fn a_side_wall_flush_with_the_lip_leaves_room_to_pull_up() {
    for sign in [-1., 1.] {
        let mut faces = floor(0., -5., FRONT).to_vec();
        faces.extend(extruded(&[(0., 0.), (0., 1.94), (BACK, 1.94)], -4., 4.));
        let x = sign * 0.42;
        faces.extend(upright((x, -FRONT), (x, -FRONT - BACK), 1.94, 5.));
        let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
        assert!((w.feet.y - 1.94).abs() < 0.01, "{w:?}");
    }
}

/// Both walls meet in front of the walker, who faces the corner of a block
/// that fills x and z below the front plane.
#[test]
fn the_outer_corner_of_a_block_is_climbed_from_close_to_it() {
    let top = 2.2;
    let tip = -FRONT;
    let mut faces = level(0., (-4., 4.), (4., -4.)).to_vec();
    faces.extend(upright((-4., tip), (0., tip), 0., top));
    faces.extend(upright((0., tip), (0., -4.), 0., top));
    faces.extend(level(top, (-4., 0.), (tip, -4.)));
    let off = 0.33 * std::f32::consts::FRAC_1_SQRT_2;
    let w = climbs(
        &stone(&faces),
        Vec3::new(off, 0., tip + off),
        std::f32::consts::FRAC_PI_4,
    );
    assert!(
        (w.feet.y - top).abs() < 0.03 && w.feet.x < 0. && w.feet.z < tip,
        "{w:?}"
    );
}

/// Two walls of a block meet away from the walker, who faces into the angle.
#[test]
fn an_inner_corner_is_climbed_with_a_hand_on_each_wall() {
    let top = 2.2;
    let tip = -FRONT;
    let mut faces = level(0., (-4., 4.), (4., -4.)).to_vec();
    faces.extend(upright((tip, tip), (4., tip), 0., top));
    faces.extend(upright((tip, tip), (tip, 4.), 0., top));
    faces.extend(level(top, (-4., tip), (4., -4.)));
    faces.extend(level(top, (tip, 4.), (tip, -4.)));
    let off = 0.52 * std::f32::consts::FRAC_1_SQRT_2;
    let w = climbs(
        &stone(&faces),
        Vec3::new(tip + off, 0., tip + off),
        std::f32::consts::FRAC_PI_4,
    );
    assert!(
        (w.feet.y - top).abs() < 0.03 && w.feet.x < tip && w.feet.z < tip,
        "{w:?}"
    );
}

/// A bar along the whole face, from `front` to `back` metres past the plane.
fn bar((front, back): (f32, f32), (low, high): (f32, f32)) -> Vec<Face> {
    let [near, far] = [front, back].map(|past| -(FRONT + past));
    [
        upright((-4., near), (4., near), low, high),
        upright((-4., far), (4., far), low, high),
        level(low, (-4., 4.), (near, far)),
        level(high, (-4., 4.), (near, far)),
    ]
    .concat()
}

fn refuses(on: &Stone, expected: fn(&ClimbRefusal) -> bool) {
    take_refusals();
    let w = jump_from(on, SHORT_OF_THE_FACE, 0.);
    let notes = take_refusals();
    assert!(!held(&w) && w.posture == Posture::Standing, "{w:?}");
    assert!(notes.iter().any(expected), "{notes:?}");
}

#[test]
fn a_thin_bar_is_held_and_climbed_over_to_the_floor_behind() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(bar((0., 0.04), (1.52, 1.55)));
    let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    assert!(w.feet.y.abs() < 0.01 && w.feet.z < -1.4, "{w:?}");
}

#[test]
fn a_post_beside_a_thin_bar_still_leaves_a_way_to_the_far_floor() {
    for sign in [-1., 1.] {
        let mut faces = floor(0., -5., 6.).to_vec();
        faces.extend(bar((0., 0.04), (1.52, 1.55)));
        let front = -FRONT - 0.5;
        faces.extend(upright((sign * 0.40, front), (sign * 2., front), 0., 5.));
        let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
        assert!(w.feet.y.abs() < 0.01 && w.feet.z < -1.4, "{w:?}");
    }
}

/// A railing on a wall, with a floor behind it higher than the one in front.
#[test]
fn a_rail_over_a_wall_is_the_hold_and_the_floor_behind_the_finish() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(&[(0., 0.), (0., 1.10), (BACK, 1.10)], -4., 4.));
    faces.extend(bar((0.05, 0.13), (1.50, 1.55)));
    let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    assert!((w.feet.y - 1.10).abs() < 0.01 && w.feet.z < -1.4, "{w:?}");
}

/// A bar at the front plane that climbs `rise` metres a metre across it.
fn climbing_bar((low, high): (f32, f32), rise: f32) -> Vec<Face> {
    let (near, far) = (-FRONT, -(FRONT + 0.08));
    let sheet = |(y0, z0): (f32, f32), (y1, z1): (f32, f32)| {
        let at = |x: f32, y: f32, z: f32| Vec3::new(x, y + rise * x, z);
        quad(
            at(-1., y0, z0),
            at(1., y0, z0),
            at(1., y1, z1),
            at(-1., y1, z1),
        )
    };
    [
        sheet((low, near), (high, near)),
        sheet((low, far), (high, far)),
        sheet((low, near), (low, far)),
        sheet((high, near), (high, far)),
    ]
    .concat()
}

/// The handrail on the stairs climbs 0.30 m a metre: its top is 0.956 up,
/// inside what a hand takes.
#[test]
fn a_rail_that_climbs_with_the_stairs_is_caught() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(climbing_bar((1.52, 1.55), 0.30));
    let w = jump_from(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    assert!(held(&w), "{w:?}: {:?}", take_refusals());
}

/// The floor in front, to just past a bar over it.
fn floor_to_the_bar() -> Vec<Face> {
    let mut faces = floor(0., -5., FRONT + 0.2).to_vec();
    faces.extend(bar((0., 0.08), (1.52, 1.55)));
    faces
}

/// Owner, 30/12/2026: a long drop behind is no reason to refuse.
#[test]
fn a_bar_over_a_long_drop_is_climbed_over_and_the_body_falls() {
    let mut faces = floor_to_the_bar();
    faces.extend(floor(-3.2, FRONT + 0.2, 6.));
    let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    assert!((w.feet.y + 3.2).abs() < 0.01 && w.feet.z < -1.0, "{w:?}");
}

#[test]
fn a_bar_with_no_floor_at_all_behind_is_not_taken() {
    refuses(&stone(&floor_to_the_bar()), |why| {
        matches!(why, ClimbRefusal::NoFloorPastTheLip)
    });
}

/// The clip stands 0.89 m past the lip. A top that ends short of that still
/// holds a body nearer the lip: it is stood on, not thrown over (owner,
/// 30/12/2026: refused only where physically impossible).
#[test]
fn a_top_short_of_the_clip_with_a_drop_behind_is_stood_on() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(
        &[(0., 0.), (0., 2.2), (0.7, 2.2), (0.7, -4.)],
        -4.,
        4.,
    ));
    faces.extend(floor(-4., FRONT + 0.7, 6.));
    let w = climbs(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    let past = -w.feet.z - FRONT;
    assert!(
        (w.feet.y - 2.2).abs() < 0.03 && (0.29..0.42).contains(&past),
        "{past} past the lip: {w:?}"
    );
}

#[test]
fn a_bar_with_a_wall_close_behind_is_not_taken() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(bar((0., 0.08), (1.52, 1.55)));
    // Room to stand beyond it, but no way there.
    let wall = -(FRONT + 0.5);
    faces.extend(upright((-4., wall), (4., wall), 0., 3.));
    refuses(&stone(&faces), |why| {
        matches!(why, ClimbRefusal::NoPull { .. })
    });
}

/// Climbs from in front and comes down on the floor behind, past `z`.
fn goes_over(on: &Stone, past: f32) {
    let w = climbs(on, SHORT_OF_THE_FACE, 0.);
    assert!(w.feet.y.abs() < 0.01 && w.feet.z < -(FRONT + past), "{w:?}");
}

/// Too thick for the clip's rear boot and too low for the vault to be tried
/// again: the hands take it from the jump.
#[test]
fn a_low_wall_the_clip_does_not_fit_is_gone_over_by_the_hands() {
    for (height, depth) in [(1., 0.2), (1., 0.3), (1.2, 0.2), (1.2, 0.3)] {
        goes_over(&stone(&obstacle(height, depth, 0.)), depth);
    }
}

#[test]
fn a_low_handrail_on_a_slope_is_gone_over() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(climbing_bar((0.97, 1.), 0.30));
    goes_over(&stone(&faces), 0.08);
}

/// A broad enough coping takes two boots side by side even when it is
/// narrower than the shoulders. One tap commits the pull, not a step off.
#[test]
fn climb_finish_stays_on_the_coping_unless_forward_is_held() {
    let height = 2.25;
    for depth in [0.34, 0.50, 0.90] {
        let on = stone(&obstacle(height, depth, 0.));
        for hz in [20, 60, 144] {
            let dt = 1. / hz as f32;
            let mut start = ready();
            start.balance.ready = true;
            start.feet = SHORT_OF_THE_FACE;
            for tick in 0..hz {
                next(
                    &mut start,
                    &on,
                    Steering {
                        jumps: tick == 0,
                        ..default()
                    },
                    dt,
                );
            }
            assert!(held(&start), "{depth} m at {hz} Hz: {start:?}");
            for keep in [false, true] {
                let mut w = start;
                let mut landed = None;
                let mut fell = false;
                for tick in 0..3 * hz {
                    let keys = Steering {
                        forward: f32::from(tick == 0 || keep),
                        ..default()
                    };
                    next(&mut w, &on, keys, dt);
                    if let Some(at) = landed {
                        if !keep {
                            assert_eq!(w.feet, at, "uncommanded travel at {hz} Hz");
                        } else if let Posture::InTheAir(jump) = w.posture {
                            assert!(jump.rises_m_s <= 0. && w.velocity_m_s.y < 0.);
                            fell = true;
                            break;
                        }
                    } else if matches!(w.posture, Posture::Climbing(c) if c.landed()) {
                        let past = -w.feet.z - FRONT;
                        assert!(
                            (w.feet.y - height).abs() < 0.01
                                && past >= 0.09
                                && past + 0.20 <= depth,
                            "missed {depth} m coping at {hz} Hz: {w:?}"
                        );
                        landed = Some(w.feet);
                    }
                }
                assert!(
                    landed.is_some() && fell == keep,
                    "{depth} m at {hz} Hz, W={keep}: {w:?}"
                );
                if !keep {
                    assert_eq!(w.posture, Posture::Standing);
                    assert_eq!(w.velocity_m_s, Vec2::ZERO);
                }
            }
        }
    }
}

#[test]
fn a_high_wall_too_narrow_for_the_boot_is_crossed() {
    goes_over(&stone(&obstacle(2.25, 0.24, 0.)), 0.24);
}

#[test]
fn climb_finish_does_not_balance_on_a_strip_under_only_one_boot() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(bar((0., 0.05), (2.1, 2.25)));
    faces.extend(level(2.25, (-4., 0.04), (-FRONT - 0.05, -FRONT - 0.50)));
    goes_over(&stone(&faces), 0.50);
}

#[test]
fn a_second_rail_behind_the_first_is_no_top_to_stand_on() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(bar((0., 0.04), (1.52, 1.55)));
    faces.extend(bar((0.45, 0.49), (1.52, 1.55)));
    goes_over(&stone(&faces), 0.49);
}

/// Points of a circle of radius `r` about `(past, y)`, from `from` to `to`
/// degrees; 0 is away from the walker, 90 up. Facets of 15 degrees, one of
/// them level at the top.
fn arc((past, y): (f32, f32), r: f32, (from, to): (f32, f32)) -> Vec<(f32, f32)> {
    let inner = (0..24_u8)
        .map(|n| 7.5 + 15. * f32::from(n))
        .filter(|&a| a > from.min(to) && a < from.max(to));
    let mut angles: Vec<f32> = inner.chain([from, to]).collect();
    angles.sort_by(f32::total_cmp);
    if from > to {
        angles.reverse();
    }
    angles
        .into_iter()
        .map(|a| {
            let (sin, cos) = a.to_radians().sin_cos();
            (past + r * cos, y + r * sin)
        })
        .collect()
}

#[test]
fn a_round_handrail_is_judged_at_its_crest() {
    let r = 0.033;
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(extruded(&arc((r, 1.52), r, (360., 0.)), -4., 4.));
    goes_over(&stone(&faces), 2. * r);
}

#[test]
fn a_half_round_coping_is_judged_at_its_crest() {
    let r = 0.1;
    let mut profile = vec![(0., 0.)];
    profile.extend(arc((r, 2.), r, (180., 0.)));
    profile.push((2. * r, 0.));
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(extruded(&profile, -4., 4.));
    goes_over(&stone(&faces), 2. * r);
}

/// Its slope runs along the hands, not across them.
#[test]
fn a_stair_rail_steeper_than_a_rock_lip_is_caught() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(climbing_bar((1.52, 1.55), 0.50));
    let w = jump_from(&stone(&faces), SHORT_OF_THE_FACE, 0.);
    assert!(held(&w), "{w:?}: {:?}", take_refusals());
}

/// Two receding walls sharing a tip straight ahead. Scale the geometry
/// and the walker together so the mesh's world-unit tolerances stay real.
fn outer_corner(opening_deg: f32, unit: f32) -> Stone {
    let (top, tip) = (2.1, -FRONT);
    let back = tip - 2. * (90. - opening_deg * 0.5).to_radians().tan();
    let mut faces = floor(0., -5., 5.).to_vec();
    faces.extend(upright((-2., back), (0., tip), 0., top));
    faces.extend(upright((0., tip), (2., back), 0., top));
    faces.push([
        Vec3::new(0., top, tip),
        Vec3::new(2., top, back),
        Vec3::new(-2., top, back),
    ]);
    for p in faces.iter_mut().flatten() {
        *p *= unit;
    }
    let mut on = stone(&faces);
    if let Stone::Square(square) = &mut on {
        square.bounds = Rect::from_center_size(Vec2::ZERO, Vec2::splat(12. * unit));
    }
    on
}

#[test]
fn grip_fit_takes_an_acute_outer_corner() {
    let on = outer_corner(75., 1.);
    let w = climbs(&on, Vec3::new(0., 0., -FRONT + 0.32), 0.);
    assert!((w.feet.y - 2.1).abs() < 0.03 && w.feet.z < -FRONT, "{w:?}");
}

#[test]
fn grip_fit_takes_a_square_outer_corner_off_centre_at_city_scale() {
    let rules = WalkRules::trial();
    let unit = rules.scale.metres(1.);
    assert!((unit - 3.).abs() < 0.001);
    let on = outer_corner(90., unit);
    let mut w = ready();
    w.balance.ready = true;
    w.facing = 4_f32.to_radians();
    w.feet = Vec3::new(0.32 * w.facing.sin(), 0., -FRONT + 0.32 * w.facing.cos()) * unit;
    take_refusals();
    for tick in 0..302 {
        let keys = Steering {
            jumps: tick == 0,
            forward: f32::from(tick == 61),
            ..default()
        };
        w.follow_keys(keys, 0., &on, &rules);
        let delta = w.pace(keys, 0., ANY_VELOCITY, &rules, 1. / 60.);
        w.step(&on, delta, &rules, 1. / 60.);
        if tick == 59 {
            assert!(held(&w), "no city grip: {w:?} {:?}", take_refusals());
        }
        if tick >= 61 {
            assert!(!held(&w) && on.is_clear(w.feet, rules.body()), "{w:?}");
            if w.posture == Posture::Standing {
                break;
            }
        }
    }
    assert_eq!(w.posture, Posture::Standing);
    assert!(
        (w.feet.y / unit - 2.1).abs() < 0.03 && w.feet.z < -FRONT * unit,
        "{w:?}"
    );
}
