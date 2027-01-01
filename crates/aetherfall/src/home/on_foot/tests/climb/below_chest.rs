//! Owner, 31/12/2026: what ends below the chest is gone over in one movement,
//! without a hang by the hands. The fitted clip takes a level rail. These are
//! the places where it has no hold.
use super::{
    super::super::{
        climb::take_refusals,
        jump::Jump,
        keys_while_hanging,
        stone::{ClimbCheck, Footing},
        walker::{TURN_RATE, turn_between, yaw_of},
    },
    grab::{held, next, next_looking},
    shapes::{bar, climbing_bar, extruded, level, upright},
    *,
};
use gt_collision::{BodySize, Flown, StepLimits, Stepped};

const RATES: [u16; 3] = [20, 60, 144];
/// 0.76 of the body's 1.74 m.
const CHEST_M: f32 = 1.322;
/// Too deep for the rear boot of the clip.
const THICK_M: f32 = 0.3;
/// The same, and nobody can stand on it.
const NO_ROOM_ON_TOP_M: f32 = 0.22;

fn at(feet: Vec3) -> Walker {
    let mut w = ready();
    w.balance.ready = true;
    w.feet = feet;
    w
}

/// Where a walker rests `before_m` metres before the front of the stone. The
/// round foot can lie on the edge of the next step.
pub(in crate::home::on_foot) fn rests_before(low: &LowObstacle, before_m: f32) -> Vec3 {
    let rules = WalkRules::in_metres();
    let place = Vec3::Z * (before_m + low.front_m - FRONT);
    let (ground, _) = low.stone.floor(place, 0.4, 0.4).expect("ground there");
    low.stone
        .step(
            place.with_y(ground),
            Vec2::ZERO,
            rules.body(),
            rules.limits(),
        )
        .feet
}

/// One press of Space from standing at `feet`, then no key until the walker
/// stands again. Whether they went over at once: never held by the hands.
struct Press {
    hung: bool,
    jumped: bool,
    walker: Walker,
}

fn press_space(on: &Stone, start: Walker, rate: u16) -> Press {
    press_space_with(on, start, default(), rate)
}

/// The same with these keys too in the picture of the press.
fn press_space_with(on: &Stone, start: Walker, held_too: Steering, rate: u16) -> Press {
    let dt = 1. / f32::from(rate);
    let mut press = Press {
        hung: false,
        jumped: false,
        walker: start,
    };
    for frame in 0..5 * rate {
        let keys = if frame == 0 {
            Steering {
                jumps: true,
                ..held_too
            }
        } else {
            default()
        };
        next(&mut press.walker, on, keys, dt);
        let w = press.walker;
        press.hung |= held(&w);
        press.jumped |= matches!(w.posture, Posture::InTheAir(_));
        assert!(on.is_clear(w.feet, WalkRules::in_metres().body()), "{w:?}");
        if w.posture == Posture::Standing || press.hung {
            break;
        }
    }
    press
}

/// Something to go over that ends below the chest, and the floor behind it.
pub(in crate::home::on_foot) struct LowObstacle {
    pub(in crate::home::on_foot) name: String,
    pub(in crate::home::on_foot) stone: Stone,
    /// How far a kerb comes out before the rail.
    front_m: f32,
    floor_behind_m: f32,
}

/// A rail one metre over the ground the walker stands on, in every place where
/// the city has one, and walls that only the hands take.
pub(in crate::home::on_foot) fn low_obstacles() -> Vec<LowObstacle> {
    let mut found = vec![
        LowObstacle {
            name: "a level rail".into(),
            stone: stone(&with_level_ground(bar((0., 0.07), (0.95, 1.)))),
            front_m: 0.,
            floor_behind_m: 0.,
        },
        rail_before_a_terrace(),
    ];
    for (kerb_m, out_m) in [(0.12, 0.10), (0.30, 0.10), (0.45, 0.15)] {
        let kerb = [(-out_m, 0.), (-out_m, kerb_m), (0.25, kerb_m), (0.25, 0.)];
        let mut faces = extruded(&kerb, -4., 4.);
        faces.extend(bar((0., 0.07), (0.95, 1.)));
        found.push(LowObstacle {
            name: format!("a rail on a kerb of {kerb_m} m"),
            stone: stone(&with_level_ground(faces)),
            front_m: out_m,
            floor_behind_m: 0.,
        });
    }
    for rise in [0.31, -0.31] {
        found.push(LowObstacle {
            name: format!("the handrail of a flight that rises {rise} m a metre"),
            stone: stone(&handrail_of_a_flight(rise)),
            front_m: 0.,
            floor_behind_m: 0.,
        });
    }
    for height in [0.8, 1., CHEST_M - 0.02] {
        found.push(LowObstacle {
            name: format!("a thick wall of {height} m"),
            stone: stone(&obstacle(height, THICK_M, 0.)),
            front_m: 0.,
            floor_behind_m: 0.,
        });
    }
    found.push(wall_at_the_foot_of_a_slope());
    found
}

fn with_level_ground(mut faces: Vec<Face>) -> Vec<Face> {
    faces.extend(floor(0., -5., 6.));
    faces
}

/// The owner's picture: the paving behind the railing lies higher.
fn rail_before_a_terrace() -> LowObstacle {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(&[(0., 0.), (0., 0.5), (3., 0.5)], -4., 4.));
    faces.extend(bar((0.05, 0.12), (0.95, 1.)));
    LowObstacle {
        name: "a rail before a terrace".into(),
        stone: stone(&faces),
        front_m: 0.,
        floor_behind_m: 0.5,
    }
}

/// The last steps to it lead down a little.
fn wall_at_the_foot_of_a_slope() -> LowObstacle {
    let ground = [(-5., 0.2), (0., 0.)];
    let wall = [(0., 1.), (THICK_M, 1.), (THICK_M, 0.), (5., 0.)];
    LowObstacle {
        name: "a thick wall at the foot of a slope".into(),
        stone: stone(&extruded(&[&ground[..], &wall[..]].concat(), -4., 4.)),
        front_m: 0.,
        floor_behind_m: 0.,
    }
}

/// The steps climb across the way, and the walker stands on a tread at 0.
fn handrail_of_a_flight(rise: f32) -> Vec<Face> {
    const TREAD_M: f32 = 0.5;
    let mut faces = climbing_bar((0.97, 1.), rise);
    for n in -9_i8..10 {
        let x = f32::from(n) * TREAD_M;
        let y = x * rise;
        let (x0, x1) = (x - TREAD_M / 2., x + TREAD_M / 2.);
        faces.extend(level(y, (x0, x1), (4., -6.)));
        faces.extend(upright((x1, 4.), (x1, -6.), y, y + TREAD_M * rise));
    }
    faces
}

#[test]
fn what_ends_below_the_chest_is_gone_over_in_one_movement() {
    let mut failures = Vec::new();
    for low in low_obstacles() {
        for rate in RATES {
            for before_m in [0.31, 0.5, 0.65] {
                take_refusals();
                let start = at(rests_before(&low, before_m));
                let press = press_space(&low.stone, start, rate);
                let w = press.walker;
                let over = w.posture == Posture::Standing
                    && w.feet.z < -FRONT - 0.3
                    && (w.feet.y - low.floor_behind_m).abs() < 0.06;
                if press.hung || press.jumped || !over {
                    failures.push(format!(
                        "{}, {before_m} m before it at {rate} Hz: hung {}, jumped {}, {:?} {:?}: {:?}",
                        low.name, press.hung, press.jumped, w.feet, w.posture, take_refusals()
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Rock that rises `up_m` in a bank too steep to stand on, this far before a low
/// wall. A short stride leans on it and is refused. A longer one gets over.
fn bank_before_a_wall(before_m: f32, up_m: f32) -> LowObstacle {
    const STEEPNESS: f32 = 1.7;
    let (foot, crest) = (-before_m, up_m / STEEPNESS - before_m);
    let top = up_m + 1.;
    let profile = [
        (-5., 0.),
        (foot, 0.),
        (crest, up_m),
        (0., up_m),
        (0., top),
        (THICK_M, top),
        (THICK_M, up_m),
        (5., up_m),
    ];
    LowObstacle {
        name: format!("a bank of {up_m} m, {before_m} m before a wall"),
        stone: stone(&extruded(&profile, -4., 4.)),
        front_m: 0.,
        floor_behind_m: up_m,
    }
}

#[test]
fn a_bank_on_the_way_to_the_hold_freezes_nobody() {
    let (mut frozen, mut over) = (Vec::new(), 0);
    for before_m in [0.4, 0.45, 0.5, 0.55, 0.6] {
        for up_m in [0.06, 0.12, 0.18, 0.24] {
            let low = bank_before_a_wall(before_m, up_m);
            for rate in RATES {
                for stands_m in [0.6, 0.65, 0.7, 0.75, 0.78] {
                    let press = press_space(&low.stone, at(rests_before(&low, stands_m)), rate);
                    over += u32::from(press.walker.feet.z < -FRONT - THICK_M);
                    if press.walker.posture != Posture::Standing {
                        frozen.push(format!("{}, from {stands_m} m at {rate} Hz", low.name));
                    }
                }
            }
        }
    }
    println!("{over} get over, {} freeze", frozen.len());
    assert!(frozen.is_empty(), "{} freeze: {frozen:#?}", frozen.len());
}

#[test]
fn the_chest_parts_the_crossing_from_the_hang() {
    for rate in RATES {
        for (top, hangs) in [
            (CHEST_M - 0.23, false),
            (CHEST_M - 0.02, false),
            (CHEST_M + 0.02, true),
            (CHEST_M + 0.30, true),
        ] {
            let on = stone(&obstacle(top, THICK_M, 0.));
            let press = press_space(&on, at(Vec3::Z * -0.44), rate);
            assert_eq!(press.hung, hangs, "{top} m at {rate} Hz");
            let over = press.walker.feet.z < -FRONT - THICK_M;
            assert_eq!(over, !hangs, "{top} m at {rate} Hz: {:?}", press.walker);
        }
    }
}

/// Somebody lower than the walker's own ground measures the same rail anew.
#[test]
fn a_rail_seen_from_a_lower_floor_is_still_hung_from() {
    let mut faces = floor(0., -5., FRONT).to_vec();
    faces.extend(extruded(&[(0., 0.), (0., 1.1), (3., 1.1)], -4., 4.));
    faces.extend(bar((0.05, 0.12), (2.05, 2.1)));
    for rate in RATES {
        let press = press_space(&stone(&faces), at(Vec3::Z * -0.44), rate);
        assert!(press.hung, "{rate} Hz: {:?}", press.walker);
    }
}

#[test]
fn nobody_hangs_where_the_way_over_a_low_rail_is_blocked() {
    let mut close = obstacle(1., NO_ROOM_ON_TOP_M, 0.);
    close.extend(wall(FRONT + 0.4, 0., 4.));
    let mut roof = obstacle(1., THICK_M, 0.);
    roof.extend(floor(2.1, FRONT - 0.2, 6.));
    let mut no_floor = floor(0., -5., FRONT).to_vec();
    no_floor.extend(bar((0., NO_ROOM_ON_TOP_M), (0., 1.)));
    for (name, faces) in [
        ("a wall close behind", close),
        ("a roof", roof),
        ("nothing behind", no_floor),
    ] {
        let on = stone(&faces);
        for rate in RATES {
            let Press {
                hung,
                jumped,
                walker,
            } = press_space(&on, at(Vec3::Z * -0.44), rate);
            assert!(
                !hung && jumped && walker.posture == Posture::Standing,
                "{name} at {rate} Hz: hung {hung}, jumped {jumped}, {walker:?}"
            );
            assert!(walker.feet.z > -FRONT, "{name} at {rate} Hz: {walker:?}");
        }
    }
}

/// A jump from farther away than Space looks for a climb meets the rail in the
/// air and goes on over it.
#[test]
fn a_running_jump_into_a_low_rail_goes_on_over_it() {
    for rate in RATES {
        let on = stone(&obstacle(1.1, THICK_M, 0.));
        let run = Steering {
            forward: 1.,
            runs: true,
            ..default()
        };
        let mut w = at(Vec3::Z * 1.);
        w.velocity_m_s = Vec2::NEG_Y * WalkRules::in_metres().run_m_s;
        let mut jumped = false;
        for frame in 0..5 * rate {
            let keys = Steering {
                jumps: frame == 0,
                ..run
            };
            next(&mut w, &on, keys, 1. / f32::from(rate));
            jumped |= matches!(w.posture, Posture::InTheAir(_));
            assert!(!held(&w), "{rate} Hz: {w:?}");
            if w.feet.z < -2.2 {
                break;
            }
        }
        assert!(jumped && w.feet.z < -2.2, "{rate} Hz: {w:?}");
    }
}

/// Keys that lead `degrees` to the right of straight at the rail.
fn keys_towards(degrees: f32) -> Steering {
    let (right, forward) = degrees.to_radians().sin_cos();
    Steering {
        forward,
        right,
        ..default()
    }
}

fn is_over(w: &Walker) -> bool {
    w.posture == Posture::Standing && w.feet.z < -FRONT - 0.3
}

/// Who stands beside it wants to cross it, whichever way the walk before has turned them.
#[test]
fn who_walked_into_a_low_obstacle_and_let_go_gets_over_it_with_space() {
    let mut failures = Vec::new();
    for low in low_obstacles() {
        for rate in RATES {
            for slant in [10., 25., 45., 65., 80.].into_iter().flat_map(|s| [s, -s]) {
                let mut w = at(rests_before(&low, 0.42));
                for frame in 0..rate {
                    let walks_in = frame < rate / 2;
                    let keys = if walks_in {
                        keys_towards(slant)
                    } else {
                        default()
                    };
                    next(&mut w, &low.stone, keys, 1. / f32::from(rate));
                }
                assert_eq!(w.velocity_m_s, Vec2::ZERO, "{}: {w:?}", low.name);
                take_refusals();
                let Press {
                    hung,
                    jumped,
                    walker,
                } = press_space(&low.stone, w, rate);
                if hung || jumped || !is_over(&walker) {
                    failures.push(format!(
                        "{}, {slant} degrees at {rate} Hz: hung {hung} jumped {jumped}, {:?} {:?}: {:?}",
                        low.name,
                        walker.feet,
                        walker.posture,
                        take_refusals()
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}: {failures:#?}", failures.len());
}

#[test]
fn who_goes_over_what_is_beside_them_turns_to_it_little_by_little() {
    let on = stone(&obstacle(1., THICK_M, 0.));
    for rate in RATES {
        let dt = 1. / f32::from(rate);
        let mut w = at(Vec3::Z * -0.44);
        w.facing = yaw_of(Vec2::X);
        for frame in 0..rate {
            let before = w.facing;
            let keys = Steering {
                jumps: frame == 0,
                ..default()
            };
            next(&mut w, &on, keys, dt);
            let turned = turn_between(before, w.facing).abs();
            assert!(turned <= TURN_RATE * dt + 0.001, "{turned} at {rate} Hz");
        }
        let left = turn_between(w.facing, yaw_of(Vec2::NEG_Y));
        assert!(left.abs() < 0.001, "{left} at {rate} Hz");
    }
}

/// A wall from the chest up in front is still held, whatever low rail is beside.
#[test]
fn a_high_lip_ahead_comes_before_a_low_one_beside() {
    const SIDE: f32 = 0.4;
    let mut faces = obstacle(1., THICK_M, 0.);
    faces.extend(upright((SIDE, 4.), (SIDE, -FRONT), 0., 2.));
    faces.extend(level(2., (SIDE, 4.), (4., -FRONT)));
    let on = stone(&faces);
    for rate in RATES {
        let mut start = at(Vec3::Z * -0.44);
        start.facing = yaw_of(Vec2::X);
        let press = press_space(&on, start, rate);
        assert!(press.hung, "{rate} Hz: {:?}", press.walker);
    }
}

/// Farther down than `deepest_fall_m`, and not so far under the top that the body rolls.
const FAR_DOWN_M: f32 = 3.5;
/// As far down as from the first landing of the west side stairs.
const NOT_FAR_DOWN_M: f32 = 2.7;

/// A low wall across +x, this far from the middle, with stone over its top: nobody gets over it.
fn walled_up_edge_across_the_way() -> Vec<Face> {
    const AT: f32 = 0.42;
    const CAP_M: f32 = 0.08;
    let across = |x: f32| ((x, 4.), (x, -FRONT));
    let [(near, near_end), (far, far_end)] = [across(AT), across(AT + CAP_M)];
    [
        upright(near, near_end, 0., 1.),
        level(1., (AT, AT + CAP_M), (4., -FRONT)),
        upright(far, far_end, 1., 6.),
    ]
    .concat()
}

/// Beside a low wall with the floor `down_m` lower behind it, without and with a refused edge ahead.
fn walls_beside_with_a_floor(down_m: f32) -> [(&'static str, Stone); 2] {
    let open = obstacle(1., THICK_M, down_m);
    let refused_ahead = [open.clone(), walled_up_edge_across_the_way()].concat();
    [
        ("nothing ahead", stone(&open)),
        ("a refused edge ahead", stone(&refused_ahead)),
    ]
}

/// Right beside the wall, and facing along it.
fn beside_the_wall() -> Walker {
    Walker {
        facing: yaw_of(Vec2::X),
        ..at(Vec3::Z * -0.44)
    }
}

/// Review 3, 01/01/2027: at a refused edge Space threw the walker over the one beside, 6.42 m down.
#[test]
fn nobody_is_thrown_far_down_over_an_edge_beside_them() {
    for (ahead, on) in walls_beside_with_a_floor(FAR_DOWN_M) {
        for rate in RATES {
            let Press {
                hung,
                jumped,
                walker,
            } = press_space(&on, beside_the_wall(), rate);
            assert!(
                !hung && jumped && walker.posture == Posture::Standing,
                "{ahead}, {rate} Hz: hung {hung}, jumped {jumped}, {walker:?}"
            );
            assert!(
                walker.feet.z > -FRONT && walker.feet.y.abs() < 0.01,
                "{ahead}, {rate} Hz: {walker:?}"
            );
        }
    }
}

#[test]
fn an_edge_beside_with_no_far_fall_is_gone_over() {
    for (ahead, on) in walls_beside_with_a_floor(NOT_FAR_DOWN_M) {
        for rate in RATES {
            let Press { hung, walker, .. } = press_space(&on, beside_the_wall(), rate);
            assert!(!hung && is_over(&walker), "{ahead}, {rate} Hz: {walker:?}");
        }
    }
}

/// Who looks at the edge or holds the key towards it has asked for the fall.
#[test]
fn a_far_fall_is_taken_over_the_edge_faced_or_named_by_a_key() {
    let on = stone(&obstacle(1., THICK_M, FAR_DOWN_M));
    let faces_it = at(Vec3::Z * -0.44);
    for (named_by, start, held_too) in [
        ("the facing", faces_it, default()),
        ("a key", beside_the_wall(), keys_towards(0.)),
    ] {
        for rate in RATES {
            let Press { hung, walker, .. } = press_space_with(&on, start, held_too, rate);
            assert!(
                !hung && is_over(&walker) && (walker.feet.y + FAR_DOWN_M).abs() < 0.01,
                "{named_by} at {rate} Hz: {walker:?}"
            );
        }
    }
}

/// Hands that hold leave the choice: W pulls up and S lets go.
#[test]
fn a_high_edge_beside_is_held_however_far_down_it_is_behind() {
    let on = stone(&obstacle(CHEST_M + 0.1, THICK_M, FAR_DOWN_M));
    for rate in RATES {
        let press = press_space(&on, beside_the_wall(), rate);
        assert!(press.hung, "{rate} Hz: {:?}", press.walker);
    }
}

/// Review of cdfc8333, 01/01/2027: with Automatic climbing the Space of the jump, still held, pulled
/// the walker over the high edge beside and far down. So did a W that leads along the wall.
#[test]
fn keys_still_held_from_the_jump_pull_nobody_far_down_over_an_edge_beside() {
    const LOOKS_ALONG_THE_WALL: f32 = -std::f32::consts::FRAC_PI_2;
    let on = stone(&obstacle(CHEST_M + 0.1, THICK_M, FAR_DOWN_M));
    for (how, forward) in [("Space", 0.), ("Space and W", 1.)] {
        for rate in RATES {
            let mut w = beside_the_wall();
            for frame in 0..2 * rate {
                w.balance.climbing.read(true, frame == 0, true);
                let keys = Steering {
                    forward,
                    jumps: frame == 0,
                    ..default()
                };
                next_looking(
                    &mut w,
                    &on,
                    keys,
                    LOOKS_ALONG_THE_WALL,
                    1. / f32::from(rate),
                );
            }
            assert!(held(&w), "{how} at {rate} Hz: {w:?}");
            w.balance.climbing.read(true, false, false);
            next(&mut w, &on, default(), 1. / f32::from(rate));
            for frame in 0..4 * rate {
                let forward = f32::from(frame < rate / 2);
                let keys = Steering {
                    forward,
                    ..default()
                };
                next(&mut w, &on, keys, 1. / f32::from(rate));
            }
            assert!(
                is_over(&w) && (w.feet.y + FAR_DOWN_M).abs() < 0.01,
                "W after {how} at {rate} Hz: {w:?}"
            );
        }
    }
}

/// Space held, and these keys too, from the press until the hands hold.
fn caught(on: &Stone, start: Walker, held_too: Steering, automatic: bool) -> Walker {
    let mut w = start;
    for frame in 0..120 {
        w.balance.climbing.read(automatic, frame == 0, true);
        let keys = Steering {
            jumps: frame == 0,
            ..held_too
        };
        next(&mut w, on, keys, 1. / 60.);
        if held(&w) {
            return w;
        }
    }
    panic!("never held the edge: {w:?}");
}

/// The line in the corner names no key that does nothing.
#[test]
fn the_line_names_space_only_where_it_does_something() {
    let on = stone(&obstacle(CHEST_M + 0.1, THICK_M, FAR_DOWN_M));
    let faced = at(Vec3::Z * -0.44);
    let w_alone = "Hanging · W pull up · S let go · G leave · Esc Menu";
    let w_or_space = "Hanging · W or Space pull up · S let go · G leave · Esc Menu";
    let kicks = "Hanging · W pull up · S let go · Space kick away · G leave · Esc Menu";
    for (start, automatic, line) in [
        (beside_the_wall(), true, w_alone),
        (faced, true, w_or_space),
        (beside_the_wall(), false, kicks),
        (faced, false, kicks),
    ] {
        let w = caught(&on, start, default(), automatic);
        let Posture::Climbing(grip) = w.posture else {
            unreachable!("held: {w:?}");
        };
        assert_eq!(keys_while_hanging(&grip, automatic, "Space"), line);
    }
}

/// A window in view, or S with it, takes the effect of a held W. Giving it back is no new press.
#[test]
fn a_w_that_was_never_let_go_pulls_nobody_up() {
    let on = stone(&obstacle(CHEST_M + 0.1, THICK_M, FAR_DOWN_M));
    let w_down = |forward: f32| Steering {
        forward,
        holds_w: true,
        ..default()
    };
    let mut w = caught(&on, beside_the_wall(), w_down(0.), false);
    let dt = 1. / 60.;
    for keys in [w_down(0.), w_down(1.)] {
        for _ in 0..60 {
            next(&mut w, &on, keys, dt);
            assert!(held(&w), "{keys:?}: {w:?}");
        }
    }
    next(&mut w, &on, default(), dt);
    next(&mut w, &on, w_down(1.), dt);
    assert!(!held(&w), "{w:?}");
}

/// Who faces the edge has asked for the fall, and where none is far nobody is asked.
#[test]
fn space_still_held_pulls_over_a_high_edge_faced_or_with_no_far_fall() {
    for (why, start, down_m) in [
        ("faced", at(Vec3::Z * -0.44), FAR_DOWN_M),
        ("no far fall", beside_the_wall(), NOT_FAR_DOWN_M),
    ] {
        let on = stone(&obstacle(CHEST_M + 0.1, THICK_M, down_m));
        for rate in RATES {
            let mut w = start;
            let mut hung = false;
            for frame in 0..5 * rate {
                w.balance.climbing.read(true, frame == 0, true);
                let keys = Steering {
                    jumps: frame == 0,
                    ..default()
                };
                next(&mut w, &on, keys, 1. / f32::from(rate));
                hung |= held(&w);
            }
            assert!(hung && is_over(&w), "{why} at {rate} Hz: {w:?}");
        }
    }
}

/// In the first person somebody runs sideways at a thin rail, which the fitted clip takes, and has
/// let go of the key. Only the speed leads to the rail then.
#[test]
fn nobody_who_slides_sideways_at_a_thin_rail_is_thrown_far_down() {
    for (down_m, crosses) in [(FAR_DOWN_M, false), (NOT_FAR_DOWN_M, true)] {
        let on = stone(&obstacle(1., 0.07, down_m));
        for rate in RATES {
            let rules = WalkRules::in_metres();
            let dt = 1. / f32::from(rate);
            let mut w = beside_the_wall();
            let looks_along = w.facing;
            w.velocity_m_s = Vec2::NEG_Y;
            for frame in 0..4 * rate {
                let keys = Steering {
                    jumps: frame == 0,
                    ..default()
                };
                next(&mut w, &on, keys, dt);
                w.follow_the_eyes(looks_along, &on, &rules, dt);
                assert!(!held(&w), "{down_m} m at {rate} Hz: {w:?}");
            }
            assert_eq!(w.posture, Posture::Standing, "{down_m} m at {rate} Hz");
            assert_eq!(is_over(&w), crosses, "{down_m} m at {rate} Hz: {w:?}");
        }
    }
}

/// Somebody beside a low rail who goes along it at `speed_m_s`, towards +x.
fn goes_along(speed_m_s: f32) -> Walker {
    let mut w = at(Vec3::new(-3.5, 0., -0.44));
    w.facing = yaw_of(Vec2::X);
    w.velocity_m_s = Vec2::X * speed_m_s;
    w
}

/// Nobody who goes along a low rail is pulled over it sideways.
#[test]
fn a_jump_on_the_way_along_a_low_rail_stays_a_jump() {
    let on = stone(&obstacle(1.1, THICK_M, 0.));
    let WalkRules {
        walk_m_s, run_m_s, ..
    } = WalkRules::in_metres();
    for rate in RATES {
        for speed_m_s in [walk_m_s, run_m_s] {
            for keeps_the_key in [true, false] {
                let mut w = goes_along(speed_m_s);
                let along = Steering {
                    runs: speed_m_s == run_m_s,
                    ..keys_towards(90.)
                };
                for frame in 0..rate {
                    let keys = Steering {
                        jumps: frame == 0,
                        ..if keeps_the_key || frame == 0 {
                            along
                        } else {
                            default()
                        }
                    };
                    next(&mut w, &on, keys, 1. / f32::from(rate));
                    if w.posture == Posture::Standing {
                        break;
                    }
                    assert!(
                        matches!(w.posture, Posture::InTheAir(_)),
                        "{speed_m_s} m/s at {rate} Hz, keeps the key {keeps_the_key}: {w:?}"
                    );
                }
                assert_eq!(w.posture, Posture::Standing);
            }
        }
    }
}

/// A wall across the way takes the speed in the air. The player still wanted to go along the rail.
#[test]
fn who_hits_a_wall_in_a_jump_along_a_low_rail_is_not_pulled_over_it() {
    let mut faces = obstacle(1.1, THICK_M, 0.);
    faces.extend(upright((0., 4.), (0., -FRONT), 0., 6.));
    let on = stone(&faces);
    let WalkRules {
        walk_m_s, run_m_s, ..
    } = WalkRules::in_metres();
    for rate in RATES {
        for speed_m_s in [walk_m_s, run_m_s] {
            for before_the_wall_m in [0.4, 0.6, 0.9] {
                let mut w = goes_along(speed_m_s);
                w.feet.x = -before_the_wall_m;
                let mut was_stopped = false;
                for frame in 0..rate {
                    let keys = Steering {
                        jumps: frame == 0,
                        ..default()
                    };
                    next(&mut w, &on, keys, 1. / f32::from(rate));
                    if w.posture == Posture::Standing {
                        break;
                    }
                    was_stopped |= w.velocity_m_s.length() < 0.5;
                    assert!(
                        matches!(w.posture, Posture::InTheAir(_)),
                        "{speed_m_s} m/s, {before_the_wall_m} m before the wall at {rate} Hz: {w:?}"
                    );
                }
                assert!(was_stopped && w.posture == Posture::Standing, "{w:?}");
            }
        }
    }
}

/// From standing, a key that is let go again before the hands can reach the rail.
#[test]
fn a_key_let_go_in_the_air_still_says_where_the_player_wanted_to_go() {
    let on = stone(&obstacle(1.1, THICK_M, 0.));
    for rate in RATES {
        for (degrees, crosses) in [(90., false), (0., true)] {
            let mut w = at(Vec3::Z * -0.3);
            w.facing = std::f32::consts::FRAC_PI_2;
            let along = Vec2::X * 0.6;
            let jump = Jump::new(w.feet, along, Vec2::ZERO, &WalkRules::in_metres());
            w.posture = Posture::InTheAir(jump);
            for frame in 0..3 * rate {
                let keys = if frame < rate / 5 {
                    keys_towards(degrees)
                } else {
                    default()
                };
                next(&mut w, &on, keys, 1. / f32::from(rate));
            }
            assert_eq!(w.posture, Posture::Standing, "{degrees} degrees, {rate} Hz");
            assert_eq!(is_over(&w), crosses, "{degrees} degrees, {rate} Hz: {w:?}");
        }
    }
}

/// The key counts and not the nose, which the way along the rail turns.
#[test]
fn a_key_towards_a_low_rail_leads_over_it_from_a_jump_along_it() {
    let on = stone(&obstacle(1.1, THICK_M, 0.));
    for rate in RATES {
        let mut w = goes_along(WalkRules::in_metres().walk_m_s);
        for frame in 0..3 * rate {
            let keys = match (frame, w.posture) {
                (0, _) => Steering {
                    jumps: true,
                    ..keys_towards(90.)
                },
                (_, Posture::InTheAir(_)) => keys_towards(0.),
                _ => default(),
            };
            next(&mut w, &on, keys, 1. / f32::from(rate));
            assert!(!held(&w), "{rate} Hz: {w:?}");
        }
        assert!(is_over(&w), "{rate} Hz: {w:?}");
    }
}

/// Between two low walls the walker goes over the one they rather face.
#[test]
fn of_two_low_walls_the_one_nearer_to_the_facing_is_gone_over() {
    const OTHER: f32 = 0.09;
    let mut faces = obstacle(1.1, THICK_M, 0.);
    faces.extend(wall(OTHER, 0., 1.1));
    faces.extend(floor(1.1, OTHER - THICK_M, OTHER));
    faces.extend(wall(OTHER - THICK_M, 0., 1.1));
    let on = stone(&faces);
    let middle = at(Vec3::Z * -(FRONT + OTHER) / 2.);
    for rate in RATES {
        for (degrees, over_the_front) in [(75., true), (-75., true), (105., false), (-105., false)]
        {
            let facing = Vec2::from_angle(f32::to_radians(degrees)).rotate(Vec2::NEG_Y);
            let start = Walker {
                facing: yaw_of(facing),
                ..middle
            };
            let Press { hung, walker, .. } = press_space(&on, start, rate);
            let over = if over_the_front {
                walker.feet.z < -FRONT - THICK_M
            } else {
                walker.feet.z > THICK_M - OTHER
            };
            assert!(!hung && over, "{degrees} degrees at {rate} Hz: {walker:?}");
        }
    }
}

/// A rail that rises along the way is held where the higher hand is over the chest.
#[test]
fn one_hand_over_the_chest_is_enough_to_hang_beside_the_walker() {
    const RISE: f32 = 0.31;
    for (middle_m, hangs) in [(CHEST_M - 0.02, true), (CHEST_M - 0.15, false)] {
        let on = stone(&with_level_ground(climbing_bar(
            (middle_m - 0.03, middle_m),
            RISE,
        )));
        for rate in RATES {
            let mut start = at(Vec3::Z * -0.44);
            start.facing = std::f32::consts::FRAC_PI_2;
            let press = press_space(&on, start, rate);
            assert_eq!(press.hung, hangs, "{middle_m} m at {rate} Hz");
        }
    }
}

/// Holding Space asks for no more looks at the stone than before.
#[test]
fn only_a_fresh_press_looks_for_the_way_straight_over() {
    let on = stone(&obstacle(1., THICK_M, 0.));
    let mut w = at(Vec3::Z * -0.44);
    let ahead = Steering {
        forward: 1.,
        ..default()
    };
    w.balance.climbing.read(true, true, true);
    for _ in 0..30 {
        w.balance.climbing.read(true, false, true);
        next(&mut w, &on, ahead, 1. / 60.);
        assert_eq!(w.posture, Posture::Standing);
    }
    let fresh = Steering {
        jumps: true,
        ..ahead
    };
    next(&mut w, &on, fresh, 1. / 60.);
    assert!(matches!(w.posture, Posture::Climbing(_)), "{w:?}");
}

/// A shut way keeps nobody longer: the wait for people and gates, and a fall.
const OUT_AGAIN_S: f32 = 2.5;

/// The stone as it is, but something that moves shuts a straight leg of the way over it.
struct Shut<'a> {
    stone: &'a Stone,
    shuts: fn(Vec3, Vec3) -> bool,
    /// Deep water has risen over all the ground.
    flooded: bool,
    /// Where something that moves leaves no room for a body.
    takes: fn(Vec3) -> bool,
}

impl Footing for Shut<'_> {
    fn step(&self, feet: Vec3, along: Vec2, body: BodySize, limits: StepLimits) -> Stepped {
        self.stone.step(feet, along, body, limits)
    }

    fn step_in_air(
        &self,
        feet: Vec3,
        velocity: Vec3,
        gravity: f32,
        seconds: f32,
        body: BodySize,
        limits: StepLimits,
    ) -> Option<Flown> {
        self.stone
            .step_in_air(feet, velocity, gravity, seconds, body, limits)
    }

    fn is_clear(&self, feet: Vec3, body: BodySize) -> bool {
        !(self.takes)(feet) && self.stone.is_clear(feet, body)
    }

    fn is_in_deep_water(&self, feet: Vec3, limits: StepLimits) -> bool {
        self.flooded || self.stone.is_in_deep_water(feet, limits)
    }

    fn climbing_stone(&self) -> Option<&Stone> {
        Some(self.stone)
    }

    fn free_for_climb(&self, from: Vec3, to: Vec3, _: BodySize, _: ClimbCheck) -> bool {
        !(self.shuts)(from, to)
    }
}

/// A fresh press before `on`, and the pictures of `seconds` after it.
fn pressed(on: &Stone, start: Walker, rate: u16, seconds: f32) -> Walker {
    let mut w = start;
    for frame in 0..=(seconds * f32::from(rate)).round() as u32 {
        let keys = Steering {
            jumps: frame == 0,
            ..default()
        };
        next(&mut w, on, keys, 1. / f32::from(rate));
    }
    w
}

#[test]
fn a_shut_way_keeps_nobody_in_the_movement_for_good() {
    for (name, on, begin) in movements_over() {
        let shut = shut_for_good(&on);
        for rate in RATES {
            for (seconds, w) in moments_of(begin(&on, rate), &on, rate) {
                let out = out_of_it(w, &shut, rate);
                assert!(
                    out.is_some(),
                    "{name}, shut after {seconds:.1} s at {rate} Hz: {w:?}"
                );
            }
        }
    }
}

fn shut_for_good(on: &Stone) -> Shut<'_> {
    Shut {
        stone: on,
        shuts: |_, _| true,
        flooded: false,
        takes: |_| false,
    }
}

type Begins = fn(&Stone, u16) -> Walker;

/// The ways over an obstacle that the player cannot let go of, each just begun.
fn movements_over() -> [(&'static str, Stone, Begins); 3] {
    let from_standing: Begins = |on, rate| pressed(on, at(Vec3::ZERO), rate, 0.);
    [
        (
            "without a hang",
            stone(&obstacle(1., THICK_M, 0.)),
            from_standing,
        ),
        (
            "the fitted vault",
            stone(&obstacle(1., 0.07, 0.)),
            from_standing,
        ),
        (
            "the pull out of a hang",
            stone(&obstacle(2.3, 3., 0.)),
            pulls_out_of_a_hang,
        ),
    ]
}

fn pulls_out_of_a_hang(on: &Stone, rate: u16) -> Walker {
    let mut w = pressed(on, at(Vec3::Z * -0.44), rate, 1.);
    assert!(held(&w), "{rate} Hz: {w:?}");
    let forward = Steering {
        forward: 1.,
        ..default()
    };
    for _ in 0..rate {
        next(&mut w, on, forward, 1. / f32::from(rate));
        if !held(&w) {
            return w;
        }
    }
    panic!("still hangs at {rate} Hz: {w:?}");
}

/// The movement that `w` has begun, at each tenth of a second until it ends.
fn moments_of(mut w: Walker, on: &Stone, rate: u16) -> Vec<(f32, Walker)> {
    let dt = 1. / f32::from(rate);
    let mut moments = vec![];
    for frame in 0..5 * rate {
        if !matches!(w.posture, Posture::Climbing(_)) {
            break;
        }
        if frame % (rate / 10) == 0 {
            moments.push((f32::from(frame) * dt, w));
        }
        next(&mut w, on, default(), dt);
    }
    assert!(moments.len() > 10, "only {} at {rate} Hz", moments.len());
    moments
}

/// Where the walker stands again, no key pressed. Nothing for who is kept too long.
fn out_of_it(mut w: Walker, shut: &Shut, rate: u16) -> Option<Walker> {
    for _ in 0..(OUT_AGAIN_S * f32::from(rate)) as u16 {
        next(&mut w, shut, default(), 1. / f32::from(rate));
        assert!(!held(&w), "hangs at {rate} Hz: {w:?}");
        assert!(
            shut.is_clear(w.feet, WalkRules::in_metres().body()),
            "{rate} Hz: {w:?}"
        );
        if w.posture == Posture::Standing {
            return Some(w);
        }
    }
    None
}

/// Over deep water, and where a box that moves is in the body's place.
#[test]
fn who_cannot_fall_where_the_way_is_shut_is_back_where_the_climb_began() {
    const LIFTED_M: f32 = 0.1;
    for (name, on, begin) in movements_over() {
        let flooded = Shut {
            flooded: true,
            ..shut_for_good(&on)
        };
        let taken = Shut {
            takes: |feet| feet.y > LIFTED_M,
            ..shut_for_good(&on)
        };
        for rate in RATES {
            let (_, lifted) = moments_of(begin(&on, rate), &on, rate)
                .into_iter()
                .find(|(_, w)| w.feet.y > LIFTED_M)
                .expect("a lifted body");
            let Posture::Climbing(climb) = lifted.posture else {
                panic!("{name}: {lifted:?}");
            };
            for (why, shut) in [("water", &flooded), ("no room", &taken)] {
                let mut w = lifted;
                for _ in 0..2 * rate {
                    next(&mut w, shut, default(), 1. / f32::from(rate));
                    assert!(
                        !matches!(w.posture, Posture::InTheAir(_)),
                        "{name}, {why}, {rate} Hz: {w:?}"
                    );
                }
                assert_eq!(w.posture, Posture::Standing, "{name}, {why}, {rate} Hz");
                assert_eq!(w.feet, climb.from, "{name}, {why}, {rate} Hz");
            }
        }
    }
}

/// Nobody waits for stone to clear the way.
#[test]
fn stone_over_the_obstacle_ends_a_lifted_climb_at_once() {
    const BEHIND_THE_FRONT_M: f32 = 1.2;
    for (name, on, begin) in movements_over() {
        let Stone::Square(square) = &on else {
            unreachable!("made by `stone`");
        };
        let walled_up = stone(
            &[
                square.faces.clone(),
                wall(BEHIND_THE_FRONT_M, 0., 6.).to_vec(),
            ]
            .concat(),
        );
        for rate in RATES {
            let mut w = begin(&on, rate);
            let mut stands_still = 0;
            for _ in 0..3 * rate {
                let before = w.feet;
                next(&mut w, &walled_up, default(), 1. / f32::from(rate));
                if !matches!(w.posture, Posture::Climbing(_)) {
                    break;
                }
                stands_still = if w.feet == before {
                    stands_still + 1
                } else {
                    0
                };
            }
            assert!(
                matches!(w.posture, Posture::InTheAir(_)) && stands_still == 0,
                "{name}, {rate} Hz, {stands_still} pictures: {w:?}"
            );
            assert!(w.feet.z > -BEHIND_THE_FRONT_M, "{name}, {rate} Hz: {w:?}");
        }
    }
}

/// Both the walk to the hold and that of the fitted clip, which has no way back here.
#[test]
fn a_refused_stride_leaves_the_walker_standing_where_they_are() {
    for (deep_m, start, walls) in [
        (THICK_M, Vec3::ZERO, vec![wall(0.45, 0., 4.)]),
        (
            0.07,
            Vec3::Z * 0.3,
            vec![wall(0.2, 0., 4.), wall(-0.53, 0., 4.)],
        ),
    ] {
        let open = obstacle(1., deep_m, 0.);
        let walled_up = stone(&[open.clone(), walls.concat()].concat());
        let open = stone(&open);
        for rate in RATES {
            let mut w = pressed(&open, at(start), rate, 0.05);
            let mut reached = w.feet;
            for _ in 0..rate / 2 {
                reached = w.feet;
                next(&mut w, &walled_up, default(), 1. / f32::from(rate));
                if w.posture == Posture::Standing {
                    break;
                }
            }
            assert_eq!(w.posture, Posture::Standing, "{deep_m} m, {rate} Hz");
            assert_eq!(w.feet, reached, "{deep_m} m, {rate} Hz");
            assert!(
                w.feet.z < start.z && w.feet.y.abs() < 0.01,
                "{deep_m} m, {rate} Hz: {w:?}"
            );
        }
    }
}

/// Past the landing it hangs over the slanted swing that the ground asks for. Only
/// the level one of the last pictures meets it.
#[test]
fn what_hangs_over_the_end_of_the_swing_is_met_at_the_press() {
    let on = stone(&obstacle(1., THICK_M, 0.));
    let hangs_there = Shut {
        stone: &on,
        shuts: |from, to| {
            const AT: f32 = -2.;
            const LOWEST_M: f32 = 0.9;
            let share = (AT - from.z) / (to.z - from.z);
            (0. ..=1.).contains(&share) && from.y.lerp(to.y, share) > LOWEST_M
        },
        ..shut_for_good(&on)
    };
    for rate in RATES {
        let mut w = at(Vec3::Z * -0.44);
        for frame in 0..2 * rate {
            let keys = Steering {
                jumps: frame == 0,
                ..default()
            };
            next(&mut w, &hangs_there, keys, 1. / f32::from(rate));
            assert!(!matches!(w.posture, Posture::Climbing(_)), "{w:?}");
        }
        assert_eq!(w.posture, Posture::Standing, "{rate} Hz");
    }
}

/// The press passes over what a walk steps on. So must the pictures, whether the
/// foot begins on the lower stone or already lies on the edge of the higher one.
#[test]
fn uneven_paving_before_a_rail_keeps_nobody_from_the_vault() {
    for up_m in [0.003, 0.006, 0.009] {
        for edge_m in [0.1, 0.25, 0.4] {
            let mut faces = floor(0., -5., edge_m).to_vec();
            faces.extend(wall(edge_m, 0., up_m));
            faces.extend(floor(up_m, edge_m, FRONT));
            faces.extend(floor(0., FRONT, 6.));
            faces.extend(bar((0., 0.07), (0.95, 1.)));
            let on = stone(&faces);
            for rate in RATES {
                let w = pressed(&on, at(Vec3::ZERO), rate, 4.);
                assert!(
                    w.posture == Posture::Standing && w.feet.z < -FRONT - 0.3,
                    "{up_m} m higher from {edge_m} m on, at {rate} Hz: {w:?}"
                );
            }
        }
    }
}

/// Hands that hold can wait for a way. A pull that has begun falls.
#[test]
fn a_hang_is_not_left_for_a_swing_that_is_shut() {
    let on = stone(&obstacle(2.3, 3., 0.));
    let shut_past_the_landing = Shut {
        stone: &on,
        shuts: |from, to| from.z.min(to.z) < -2.,
        ..shut_for_good(&on)
    };
    let forward = Steering {
        forward: 1.,
        ..default()
    };
    for rate in RATES {
        let dt = 1. / f32::from(rate);
        let mut w = pressed(&on, at(Vec3::Z * -0.44), rate, 1.);
        assert!(held(&w), "{rate} Hz: {w:?}");
        for _ in 0..2 * rate {
            next(&mut w, &shut_past_the_landing, forward, dt);
            assert!(held(&w), "{rate} Hz: {w:?}");
        }
        next(&mut w, &on, forward, dt);
        finish(&mut w, &on, rate);
        assert!((w.feet.y - 2.3).abs() < 0.01, "{rate} Hz: {w:?}");
    }
}
