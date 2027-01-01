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
/// The pose settles in a quarter of a second. Then the arms of who stands there are watched as they
/// sway, before the press.
const SETTLES_S: f32 = 0.25;
const SWAYS_S: f32 = 2.;
const STANDS_BESIDE_M: [f32; 2] = [0.35, 0.45];
/// Where a walk into it ends, and the deepest that the skin of who only stands there is in any of
/// the obstacles: the arm in a wall.
const WALKED_INTO_M: f32 = 0.31;
const DEEPEST_STANDING_M: f32 = 0.033;

/// Where the skin goes deepest into the stone, and how long after the start of the watch.
struct Deepest {
    depth_m: f32,
    seconds: f32,
    at: Vec3,
    joint: String,
}

impl std::fmt::Display for Deepest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            depth_m,
            seconds,
            at,
            joint,
        } = self;
        write!(
            f,
            "{depth_m:.4} m deep after {seconds:.2} s at {at:.3} with {joint}"
        )
    }
}

/// The pictures in which the sampled skin went deepest: how deep, which tick, and the pose.
#[derive(Default)]
struct Worst(Vec<(f32, usize, Vec<Mat4>)>);

impl Worst {
    fn keep(&mut self, depth_m: f32, tick: usize, palette: Vec<Mat4>) {
        self.0.push((depth_m, tick, palette));
        self.0.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.0.truncate(WORST_PICTURES);
    }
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
    /// While they only stood there, and from the press on.
    stood: Deepest,
    deepest: Deepest,
}

impl Crossing {
    /// Over it at once, with the skin never deeper in the stone than `most_m` from the press on.
    fn is_clean(&self, start: &Vec3, heading: Vec2, rules: &WalkRules, most_m: f32) -> bool {
        let went = (self.walker.feet - start).xz().dot(heading);
        !self.hung
            && self.walker.posture == Posture::Standing
            && rules.scale.real(went) > 0.6
            && self.deepest.depth_m <= most_m
    }
}

/// Stands still for a while, presses Space once and watches until the walker stands again.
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
    let ticks = |seconds: f32| (seconds * f32::from(rate)).round() as usize;
    let settled = ticks(SETTLES_S);
    let press = settled + ticks(SWAYS_S);
    let (mut hung, mut climbed) = (false, false);
    let (mut standing, mut crossing) = (Worst::default(), Worst::default());
    for tick in 0..press + ticks(4.) {
        let keys = Steering {
            jumps: tick == press,
            ..default()
        };
        frame_of(app, keys, 1. / f32::from(rate));
        let world = app.world();
        let walk = world.resource::<OnFoot>();
        hung |= crate::home::on_foot::hanging(walk);
        if tick < settled {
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
        if tick < press {
            standing.keep(depth_m, tick - settled, palette);
        } else {
            crossing.keep(depth_m, tick - press, palette);
        }
    }
    let world = app.world();
    let measured = |worst: Worst| {
        let ((depth_m, index, at), tick) = worst
            .0
            .into_iter()
            .map(|(_, tick, palette)| (deepest_of(world, &whole, palette), tick))
            .max_by(|a, b| a.0.0.total_cmp(&b.0.0))
            .expect("a picture");
        let joint = strongest_joint(&whole, &whole.points[index]);
        Deepest {
            depth_m,
            seconds: tick as f32 / f32::from(rate),
            at: (at - feet) / rules.scale.metres(1.),
            joint: world.get::<Name>(joint).expect("a named joint").to_string(),
        }
    };
    Crossing {
        hung,
        walker: world.resource::<OnFoot>().walker,
        stood: measured(standing),
        deepest: measured(crossing),
    }
}

/// Every start that does not lead cleanly over, at each picture rate.
fn unclean(starts: impl Fn() -> Vec<Start>, most_m: f32) -> Vec<String> {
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
                stood,
                deepest,
            } = &crossing;
            let went = (walker.feet - feet) / rules.scale.metres(1.);
            let line = format!(
                "{name} at {rate} Hz: hung {hung}, {deepest}, stood there {stood}, \
                 went {went:.2}, {:?}",
                walker.posture
            );
            println!("SKIN {line}");
            if !crossing.is_clean(&feet, heading, &rules, most_m) {
                found.push(line);
            }
        }
    }
    found
}

/// So far before each of the low obstacles, turned to `facing`. All of them lie to the north.
fn before_low_obstacles(distances_m: &[f32], facing: Vec2) -> Vec<Start> {
    distances_m
        .iter()
        .flat_map(|&before_m| {
            low_obstacles().into_iter().map(move |low| Start {
                name: format!("{}, {before_m} m from it", low.name),
                feet: rests_before(&low, before_m),
                stone: low.stone,
                rules: WalkRules::in_metres(),
                heading: Vec2::NEG_Y,
                facing,
            })
        })
        .collect()
}

#[test]
#[ignore = "opens the installed surveyor"]
fn the_surveyors_skin_stays_out_of_a_low_obstacle_on_the_way_over() {
    let failures = unclean(
        || before_low_obstacles(&[0.35, 0.65], Vec2::NEG_Y),
        DEEPEST_M,
    );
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

fn before_a_railing((place, heading): (Vec3, Vec2)) -> Start {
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
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn the_surveyors_skin_stays_out_of_the_citys_low_railings() {
    let failures = unclean(|| RAILINGS.map(before_a_railing).into(), DEEPEST_M);
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "opens the installed surveyor"]
fn the_surveyors_skin_stays_out_of_a_low_obstacle_that_they_stood_beside() {
    let failures = unclean(
        || before_low_obstacles(&STANDS_BESIDE_M, Vec2::X),
        DEEPEST_M,
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

/// One limit for all obstacles. At a single one the way over may go deeper than standing before it:
/// the shins 1.8 cm into the rail on a kerb of 0.12 m, where standing touches nothing.
#[test]
#[ignore = "opens the installed surveyor"]
fn the_way_over_from_where_a_walk_ends_stays_within_the_deepest_standing_arm() {
    let failures = unclean(
        || before_low_obstacles(&[WALKED_INTO_M], Vec2::X),
        DEEPEST_STANDING_M,
    );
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
