//! The surveyor's own skin on the way straight over what ends below the chest.
use super::*;
use crate::home::on_foot::{
    tests::climb::below_chest::{low_obstacles, rests_before},
    walker::yaw_of,
};

/// As deep as any other climb may press the skin into the stone.
const DEEPEST_M: f32 = 0.035;
/// Enough of the skin to find the worst pictures, which are then measured whole.
const SAMPLED: usize = 8_000;
const WORST_PICTURES: usize = 6;
/// At 0.31 m, where a walk into it ends, the arm of who only stands there is 3 cm in the stone already.
const STANDS_BESIDE_M: [f32; 2] = [0.35, 0.45];

/// Where the skin goes deepest into the stone on one crossing.
struct Deepest {
    depth_m: f32,
    seconds: f32,
    at: Vec3,
    joint: String,
}

/// Where somebody stands who presses Space once, and what lies before them.
struct Start {
    name: String,
    stone: Stone,
    rules: WalkRules,
    feet: Vec3,
    heading: Vec2,
    facing: Vec2,
}

struct Crossing {
    hung: bool,
    walker: Walker,
    deepest: Deepest,
}

impl Crossing {
    /// Over it at once with the skin out of the stone.
    fn is_clean(&self, start: &Vec3, heading: Vec2, rules: &WalkRules) -> bool {
        let went = (self.walker.feet - start).xz().dot(heading);
        !self.hung
            && self.walker.posture == Posture::Standing
            && rules.scale.real(went) > 0.6
            && self.deepest.depth_m <= DEEPEST_M
    }
}

/// Stands still until the pose has settled, presses Space once and watches until the walker stands.
fn cross(app: &mut App, start: Start, rate: u16) -> Crossing {
    let Start {
        stone,
        rules,
        feet,
        heading,
        facing,
        ..
    } = start;
    let ahead = heading.extend(0.).xzy();
    let probe = SkinProbe::new(&stone, feet, ahead, &rules);
    app.insert_resource(stone);
    {
        let mut walk = app.world_mut().resource_mut::<OnFoot>();
        let reach = walk.walker.balance.reach;
        walk.rules = rules;
        walk.walker = Walker {
            feet,
            facing: yaw_of(facing),
            has_climb: true,
            ..default()
        };
        walk.walker.balance.ready = true;
        walk.walker.balance.reach = reach;
    }
    let sampled = Soles::thinned(app.world_mut(), f32::INFINITY, SAMPLED);
    let whole = Soles::thinned(app.world_mut(), f32::INFINITY, usize::MAX);
    let deepest_of = |world: &World, skin: &Soles, palette: Vec<Mat4>| {
        let stone = world.resource::<Stone>();
        skin.placed(palette)
            .enumerate()
            .map(|(i, at)| (probe.depth_in_stone(stone, at), i, at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("a skin with points")
    };
    let press = usize::from(rate) / 4;
    let (mut hung, mut climbed) = (false, false);
    let mut worst: Vec<(f32, usize, Vec<Mat4>)> = Vec::new();
    for tick in 0..press + usize::from(rate) * 4 {
        let keys = Steering {
            jumps: tick == press,
            ..default()
        };
        frame_of(app, keys, 1. / f32::from(rate));
        let world = app.world();
        let walk = world.resource::<OnFoot>();
        hung |= crate::home::on_foot::hanging(walk);
        if tick < press {
            continue;
        }
        // A free fall after the climb and the standing after it are no part of it.
        match walk.walker.posture {
            Posture::Climbing(_) => climbed = true,
            Posture::Standing if tick > press => break,
            _ if climbed => continue,
            _ => {}
        }
        let palette = sampled.palette(world);
        let depth_m = deepest_of(world, &sampled, palette.clone()).0;
        worst.push((depth_m, tick - press, palette));
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        worst.truncate(WORST_PICTURES);
    }
    let world = app.world();
    let ((depth_m, index, at), tick) = worst
        .into_iter()
        .map(|(_, tick, palette)| (deepest_of(world, &whole, palette), tick))
        .max_by(|a, b| a.0.0.total_cmp(&b.0.0))
        .expect("a picture");
    let joint = strongest_joint(&whole, &whole.points[index]);
    Crossing {
        hung,
        walker: world.resource::<OnFoot>().walker,
        deepest: Deepest {
            depth_m,
            seconds: tick as f32 / f32::from(rate),
            at: (at - feet) / rules.scale.metres(1.),
            joint: world.get::<Name>(joint).expect("a named joint").to_string(),
        },
    }
}

/// Every start that does not lead cleanly over, at each picture rate.
fn unclean(starts: impl Fn() -> Vec<Start>) -> Vec<String> {
    let (mut app, _file) = loaded(Source::Tidewarden);
    let mut found = Vec::new();
    for rate in [20, 60, 144] {
        for start in starts() {
            let (name, feet, heading, rules) =
                (start.name.clone(), start.feet, start.heading, start.rules);
            let crossing = cross(&mut app, start, rate);
            let Crossing {
                hung,
                walker,
                deepest,
            } = &crossing;
            let went = (walker.feet - feet) / rules.scale.metres(1.);
            let line = format!(
                "{name} at {rate} Hz: hung {hung}, {:.4} m deep after {:.2} s at {:.3} with {}, \
                 went {went:.2}, {:?}",
                deepest.depth_m, deepest.seconds, deepest.at, deepest.joint, walker.posture
            );
            println!("SKIN {line}");
            if !crossing.is_clean(&feet, heading, &rules) {
                found.push(line);
            }
        }
    }
    found
}

#[test]
#[ignore = "opens the installed surveyor"]
fn the_surveyors_skin_stays_out_of_a_low_obstacle_on_the_way_over() {
    let failures = unclean(|| {
        [0.35, 0.65]
            .into_iter()
            .flat_map(|before_m| {
                low_obstacles().into_iter().map(move |low| Start {
                    name: format!("{}, {before_m} m before it", low.name),
                    feet: rests_before(&low, before_m),
                    stone: low.stone,
                    rules: WalkRules::in_metres(),
                    heading: Vec2::NEG_Y,
                    facing: Vec2::NEG_Y,
                })
            })
            .collect()
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Beside railings of the installed city: east, south, height over the root and where to.
/// The first two are the forecourt's railing on its low wall, in the owner's picture.
const RAILINGS: [(Vec3, Vec2); 7] = [
    (Vec3::new(-29.9, 9., 206.5), Vec2::NEG_X),
    (Vec3::new(-29.9, 9., 203.93), Vec2::NEG_X),
    (Vec3::new(-42.6, 18., 200.6), Vec2::X),
    (Vec3::new(-42.6, 21.5, 188.6), Vec2::X),
    (Vec3::new(-42.6, 32., 162.5), Vec2::X),
    (Vec3::new(-37.7, 15., 190.05), Vec2::X),
    (Vec3::new(54.5, 37., 83.1), Vec2::NEG_Y),
];

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn the_surveyors_skin_stays_out_of_the_citys_low_railings() {
    let failures = unclean(|| {
        RAILINGS
            .into_iter()
            .map(|(place, heading)| {
                let rules = WalkRules::trial();
                let place = place + Vec3::Y * ROOT;
                let stone = installed_stone(place);
                Start {
                    name: format!("east {}, south {}", place.x, place.z),
                    feet: feet_under(&stone, place, &rules),
                    stone,
                    rules,
                    heading,
                    facing: heading,
                }
            })
            .collect()
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "opens the installed surveyor"]
fn the_surveyors_skin_stays_out_of_a_low_obstacle_that_they_stood_beside() {
    let failures = unclean(|| {
        STANDS_BESIDE_M
            .into_iter()
            .flat_map(|before_m| {
                low_obstacles().into_iter().map(move |low| Start {
                    name: format!("{}, {before_m} m beside it", low.name),
                    feet: rests_before(&low, before_m),
                    stone: low.stone,
                    rules: WalkRules::in_metres(),
                    heading: Vec2::NEG_Y,
                    facing: Vec2::X,
                })
            })
            .collect()
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "opens the installed surveyor"]
fn the_chest_of_the_rules_is_the_surveyors_own() {
    let (app, _file) = loaded(Source::Tidewarden);
    let world = app.world();
    let skin = world
        .get::<Skin>(world.resource::<OnFoot>().figure)
        .unwrap();
    let height_of = |joint: Option<usize>| {
        let joint = joint.expect("a full skeleton");
        skin.joint(&skin.bind, joint).translation.y
    };
    let rig = skin.layout();
    let measured = height_of(rig.chest).midpoint(height_of(rig.neck));
    let rules = WalkRules::in_metres();
    let written = rules.body().height_m * rules.climb.chest_share;
    assert!(
        (written - measured).abs() < 0.01,
        "the rules say {written} m, the skeleton {measured} m"
    );
}

// TEMPORARY: what the probe sees at the reading of 0.4976 m.
#[test]
#[ignore = "opens the installed surveyor"]
fn temporary_look_at_the_handrail() {
    let rules = WalkRules::in_metres();
    for low in low_obstacles()
        .into_iter()
        .filter(|low| low.name.contains("rises 0.31"))
    {
        let feet = rests_before(&low, 0.35);
        let probe = SkinProbe::new(&low.stone, feet, Vec3::NEG_Z, &rules);
        println!("TRACE feet {feet:?}");
        for dx in [-0.004_f32, -0.002, -0.001, 0., 0.001, 0.002, 0.004] {
            for dy in [-0.02_f32, 0., 0.01] {
                let p = feet + Vec3::new(0.252 + dx, 0.134 + dy, -0.415);
                let outside = p - probe.ahead;
                let way = low.stone.ball_way(outside, p, 0.001);
                let top = low.stone.floor(p.with_y(feet.y + 3.), 0., 4.);
                let from = probe.space.metres(p);
                let cast = |dir: Vec3| {
                    probe
                        .patch
                        .cast_ray(Vec3::ZERO, Quat::IDENTITY, from, dir, 1., false)
                        .map(|(distance, _)| distance)
                };
                println!(
                    "TRACE {p:?} depth {:.4} way {way} top {top:?} sides {:?} {:?} up {:?} down {:?}",
                    probe.depth_in_stone(&low.stone, p),
                    cast(Vec3::X),
                    cast(Vec3::NEG_X),
                    cast(Vec3::Y),
                    cast(Vec3::NEG_Y)
                );
            }
        }
    }
    let (mut app, _file) = loaded(Source::Tidewarden);
    for before_m in STANDS_BESIDE_M {
        for low in low_obstacles() {
            if low.name.contains("rises 0.31") {
                let start = Start {
                    name: low.name.clone(),
                    feet: rests_before(&low, before_m),
                    stone: low.stone,
                    rules,
                    heading: Vec2::NEG_Y,
                    facing: Vec2::X,
                };
                let feet = start.feet;
                let crossing = cross(&mut app, start, 60);
                println!(
                    "TRACE alone {before_m}: {} at {:?} after {} with {}",
                    crossing.deepest.depth_m,
                    feet + crossing.deepest.at,
                    crossing.deepest.seconds,
                    crossing.deepest.joint
                );
            }
        }
    }
}
