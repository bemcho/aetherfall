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

#[test]
fn a_rounded_lip_is_not_held_for_now() {
    let on = block(&[
        (0., 0.),
        (0., 2.10),
        (0.04, 2.20),
        (0.12, 2.26),
        (0.24, 2.28),
        (BACK, 2.28),
    ]);
    refuses(&on, |why| matches!(why, ClimbRefusal::SlopedTop { .. }));
}

#[test]
fn a_top_sloping_30_degrees_is_not_held_for_now() {
    let on = block(&[(0., 0.), (0., 2.15), (0.50, 2.44), (BACK, 2.44)]);
    refuses(&on, |why| matches!(why, ClimbRefusal::SlopedTop { .. }));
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
fn hands_too_far_apart_in_height_do_not_hold() {
    let on = stepped(&[(-4., 1.90), (-0.10, 2.25)], 4.);
    refuses(&on, |why| matches!(why, ClimbRefusal::UnevenHands { .. }));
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
fn climbing_bar(rise: f32) -> Vec<Face> {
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
        sheet((1.52, near), (1.55, near)),
        sheet((1.52, far), (1.55, far)),
        sheet((1.52, near), (1.52, far)),
        sheet((1.55, near), (1.55, far)),
    ]
    .concat()
}

/// The handrail on the stairs climbs 0.30 m a metre: its top is 0.956 up,
/// inside what a hand takes.
#[test]
fn a_rail_that_climbs_with_the_stairs_is_caught() {
    let mut faces = floor(0., -5., 6.).to_vec();
    faces.extend(climbing_bar(0.30));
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

/// The clip stands 0.89 m past the lip. A top that ends short of that is not
/// thrown over: it stays refused until a walker can stand nearer the lip.
#[test]
fn a_top_too_short_for_the_clip_with_a_drop_behind_is_not_climbed_over() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(
        &[(0., 0.), (0., 2.2), (0.7, 2.2), (0.7, -4.)],
        -4.,
        4.,
    ));
    faces.extend(floor(-4., FRONT + 0.7, 6.));
    refuses(&stone(&faces), |why| {
        matches!(why, ClimbRefusal::NoFloorPastTheLip)
    });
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
