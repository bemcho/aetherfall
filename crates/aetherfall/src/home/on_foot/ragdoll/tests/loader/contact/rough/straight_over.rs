//! The surveyor's own skin on the way straight over what ends below the chest.
use super::*;
use crate::home::on_foot::tests::climb::below_chest::low_obstacles;

/// As deep as any other climb may press the skin into the stone.
const DEEPEST_M: f32 = 0.035;
/// Enough of the skin to find the worst pictures, which are then measured whole.
const SAMPLED: usize = 8_000;
const WORST_PICTURES: usize = 6;

/// Where the skin goes deepest into the stone on one crossing.
struct Deepest {
    depth_m: f32,
    seconds: f32,
    at: Vec3,
    joint: String,
}

struct Crossing {
    hung: bool,
    walker: Walker,
    deepest: Deepest,
}

/// One press of Space from `start`, until a little after the walker stands.
fn cross(app: &mut App, stone: Stone, start: Vec3, rate: u16) -> Crossing {
    const PRESS: usize = 2;
    let rules = WalkRules::in_metres();
    prepare(app, stone);
    app.world_mut().resource_mut::<OnFoot>().walker.feet = start;
    let sampled = Soles::thinned(app.world_mut(), f32::INFINITY, SAMPLED);
    let whole = Soles::thinned(app.world_mut(), f32::INFINITY, usize::MAX);
    let probe = SkinProbe::new(app.world().resource::<Stone>(), start, Vec3::NEG_Z, &rules);
    let deepest_of = |world: &World, skin: &Soles, palette: Vec<Mat4>| {
        let stone = world.resource::<Stone>();
        skin.placed(palette)
            .enumerate()
            .map(|(i, at)| (probe.depth_in_stone(stone, at), i, at))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("a skin with points")
    };
    let mut hung = false;
    let mut worst: Vec<(f32, usize, Vec<Mat4>)> = Vec::new();
    let mut stood = 0;
    for tick in 0..usize::from(rate) * 4 {
        let keys = Steering {
            jumps: tick == PRESS,
            ..default()
        };
        frame_of(app, keys, 1. / f32::from(rate));
        let world = app.world();
        let walk = world.resource::<OnFoot>();
        hung |= crate::home::on_foot::hanging(walk);
        if tick < PRESS {
            continue;
        }
        let palette = sampled.palette(world);
        worst.push((
            deepest_of(world, &sampled, palette.clone()).0,
            tick - PRESS,
            palette,
        ));
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        worst.truncate(WORST_PICTURES);
        stood += usize::from(walk.walker.posture == Posture::Standing);
        if stood > usize::from(rate) / 3 {
            break;
        }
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
            at,
            joint: world.get::<Name>(joint).expect("a named joint").to_string(),
        },
    }
}

#[test]
#[ignore = "opens the installed surveyor"]
fn the_surveyors_skin_stays_out_of_a_low_obstacle_on_the_way_over() {
    let (mut app, _file) = loaded(Source::Tidewarden);
    let mut failures = Vec::new();
    for rate in [20, 60, 144] {
        for before_m in [0.35, 0.7] {
            for low in low_obstacles() {
                let start = Vec3::Z * (before_m - 0.79);
                let Crossing {
                    hung,
                    walker,
                    deepest,
                } = cross(&mut app, low.stone, start, rate);
                let line = format!(
                    "{}, {before_m} m before it at {rate} Hz: hung {hung}, {:.4} m deep after {:.2} s \
                     at {:.3} with {}, ends {:.2} {:?}",
                    low.name,
                    deepest.depth_m,
                    deepest.seconds,
                    deepest.at,
                    deepest.joint,
                    walker.feet,
                    walker.posture
                );
                println!("SKIN {line}");
                let over = walker.posture == Posture::Standing && walker.feet.z < -1.;
                if hung || !over || deepest.depth_m > DEEPEST_M {
                    failures.push(line);
                }
            }
        }
    }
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
