//! Owner, 31/12/2026: over an obstacle below the chest the surveyor goes in one movement and never
//! hangs from it by the hands. Every such rail and low wall that a walk through the installed city
//! can reach, from standing, walking and running.
use super::{
    side_flights::{BESIDE, OnTheStairs, RAILS},
    *,
};
use crate::home::on_foot::walker::yaw_of;
use std::collections::{BTreeMap, BTreeSet};

/// Places to stand are tried this far apart, in city units.
const APART: f32 = 2.;
/// One of them is walked to in this many strides.
const STRIDES: u16 = 5;
/// An obstacle is tried once in a stretch this long, in city units.
const STRETCH: f32 = 9.;
/// A tile of the walk through the city, so that it reads each cell of stone only a few times.
const TILE: f32 = 32.;
/// What stops a body at this height, in real metres, is looked at.
const SHIN_M: f32 = 0.5;
/// From here on an edge is an obstacle and no step, in real metres.
const LOWEST_M: f32 = 0.45;
/// Obstacles are listed up to this height, in real metres.
const HIGHEST_M: f32 = 1.6;
/// From the obstacle to the feet with Space from standing, and where a walk and a run at it begin.
const STANDS_M: f32 = 0.42;
const WALKS_FROM_M: f32 = 1.1;

const WAYS: [Vec2; 4] = [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y];

/// A place on the grid, and its floor to the nearest city unit.
type Spot = (i32, i32, i32);

/// An edge in the way, seen from where the surveyor stands before it.
#[derive(Clone, Copy, Debug)]
struct Obstacle {
    feet: Vec3,
    heading: Vec2,
    /// From the feet to the obstacle, and its top over them, in real metres.
    ahead_m: f32,
    top_m: f32,
}

/// A try is over after so many frames. Hands that do not pull up by then never do.
const LONGEST: u32 = 300;

/// What a press of Space came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    /// Over it or on top of it in one movement.
    Over,
    /// The hands held it, and then W led over it.
    HangsThenOver,
    Hangs,
    Jumps,
    Nothing,
}

fn spot_of(feet: Vec3) -> Spot {
    let [east, south] = [feet.x, feet.z].map(|at| (at / APART).round() as i32);
    (east, south, feet.y.round() as i32)
}

fn tile_of(feet: Vec3) -> (i32, i32) {
    let [east, south] = [feet.x, feet.z].map(|at| (at / TILE).floor() as i32);
    (east, south)
}

/// The compass square, over its paving.
const SQUARE: Vec3 = Vec3::new(0., ROOT + 37., 60.);

/// Everywhere a walk from these places leads to, a tile of the city at a time.
fn walked_places(city: &mut OnTheStairs, visit: &mut impl FnMut(&Stone, Vec3)) -> usize {
    let starts: Vec<Vec3> = RAILS
        .iter()
        .map(|rail| rail.place(0.5, BESIDE))
        .chain([ROCK, RAIL, COURT, SQUARE])
        .map(|place| city.standing_at(place, Vec2::X).feet)
        .collect();
    let mut seen: BTreeSet<Spot> = starts.iter().copied().map(spot_of).collect();
    let mut last = tile_of(starts[0]);
    let mut waiting: BTreeMap<_, Vec<Vec3>> = BTreeMap::new();
    for start in starts {
        waiting.entry(tile_of(start)).or_default().push(start);
    }
    // The nearest tile next, so that the stone round it is still held.
    while let Some(tile) = waiting
        .keys()
        .copied()
        .min_by_key(|tile| (tile.0 - last.0).abs() + (tile.1 - last.1).abs())
    {
        last = tile;
        println!("LOW tile {tile:?}, {} places so far", seen.len());
        let mut here = waiting.remove(&tile).expect("a waiting tile");
        while let Some(feet) = here.pop() {
            let rules = city.rules;
            let stone = city.stone_at(feet);
            visit(stone, feet);
            for way in WAYS {
                let Some(next) = walked_to(stone, feet, way * APART, &rules) else {
                    continue;
                };
                if seen.insert(spot_of(next)) {
                    if tile_of(next) == tile {
                        here.push(next);
                    } else {
                        waiting.entry(tile_of(next)).or_default().push(next);
                    }
                }
            }
        }
    }
    seen.len()
}

fn walked_to(stone: &Stone, feet: Vec3, way: Vec2, rules: &WalkRules) -> Option<Vec3> {
    let mut at = feet;
    for _ in 0..STRIDES {
        let step = stone.step(at, way / f32::from(STRIDES), rules.body(), rules.limits());
        if step.blocked || stone.is_in_deep_water(step.feet, rules.limits()) {
            return None;
        }
        at = step.feet;
    }
    Some(at)
}

/// The low edge before somebody who stands at `feet`, if there is one within a stride.
fn obstacle_ahead(stone: &Stone, feet: Vec3, heading: Vec2, rules: &WalkRules) -> Option<Obstacle> {
    let m = |v| rules.scale.metres(v);
    let along = heading.extend(0.).xzy();
    let from = feet + Vec3::Y * m(SHIN_M);
    let ball = 0.1;
    let way = stone.ball_way(from, from + along * m(1.), m(ball));
    if way >= 1. {
        return None;
    }
    let ahead_m = way + ball;
    let top = (0..=8_u8)
        .filter_map(|n| {
            let at = feet + along * m(ahead_m + 0.02 * f32::from(n));
            stone.floor(at.with_y(feet.y + m(2.5)), 0., m(2.5 - LOWEST_M))
        })
        .map(|(y, _)| y)
        .max_by(f32::total_cmp)?;
    let top_m = rules.scale.real(top - feet.y);
    (top_m <= HIGHEST_M).then_some(Obstacle {
        feet,
        heading,
        ahead_m,
        top_m,
    })
}

/// The obstacles of the city, one for each stretch, heading and level.
fn obstacles(city: &mut OnTheStairs) -> Vec<Obstacle> {
    let rules = city.rules;
    let mut found = BTreeMap::new();
    let places = walked_places(city, &mut |stone, feet| {
        for (side, heading) in WAYS.into_iter().enumerate() {
            let Some(edge) = obstacle_ahead(stone, feet, heading, &rules) else {
                continue;
            };
            let front = feet.xz() + heading * rules.scale.metres(edge.ahead_m);
            let key = (
                (front.dot(heading.perp()) / STRETCH).floor() as i32,
                front.dot(heading).round() as i32,
                (feet.y / 3.).round() as i32,
                side,
            );
            found.entry(key).or_insert(edge);
        }
    });
    println!("LOW walked to {places} places, {} obstacles", found.len());
    found.into_values().collect()
}

/// One press of Space before an obstacle.
struct Try {
    came_to: Outcome,
    /// The obstacle's top and the end of the try over its start, in real metres.
    top_m: f32,
    ends_m: f32,
    /// The lip the hands hung from over the start. It can lie behind and above the obstacle's edge.
    hung_m: Option<f32>,
    /// What refused on the picture of the press.
    refused: Vec<ClimbRefusal>,
}

impl Try {
    fn hangs_below_the_chest(&self, rules: &WalkRules) -> bool {
        let chest_m = rules.scale.real(rules.body().height_m) * rules.climb.chest_share;
        self.hung_m.is_some_and(|lip_m| lip_m < chest_m)
    }
}

/// Space before `edge`, W while the hands hold, until the surveyor stands again. Nothing where no
/// one can stand to try it.
fn press(city: &mut OnTheStairs, edge: &Obstacle, keys: Keys) -> Option<Try> {
    let rules = city.rules;
    let m = |v| rules.scale.metres(v);
    let back = match keys {
        Keys::Space => STANDS_M,
        _ => WALKS_FROM_M,
    };
    let place = edge.feet + (edge.heading * m(edge.ahead_m - back)).extend(0.).xzy();
    let stone = city.stone_at(place);
    let (ground, _) = stone.floor(place, m(0.5), m(0.5))?;
    let limits = rules.limits();
    let stood = stone.step(place.with_y(ground), Vec2::ZERO, rules.body(), limits);
    if stood.blocked
        || !stone.is_clear(stood.feet, rules.body())
        || stone.is_in_deep_water(stood.feet, limits)
    {
        return None;
    }
    let start = Walker {
        feet: stood.feet,
        facing: yaw_of(edge.heading),
        ..city.surveyor
    };
    let (mut walker, yaw) = (start, start.facing);
    let (mut hung_m, mut left) = (None, false);
    let mut refused = None;
    for frame in 0..LONGEST {
        let hangs = matches!(walker.posture, Posture::Climbing(climb) if climb.hanging());
        let steering = if left {
            Steering {
                forward: f32::from(hangs),
                ..default()
            }
        } else {
            keys.at(frame)
        };
        take_refusals();
        city.step(&mut walker, steering, yaw, FRAME_S);
        if steering.jumps {
            refused = Some(take_refusals());
        }
        if let Posture::Climbing(climb) = walker.posture
            && climb.hanging()
        {
            hung_m = climb
                .held_lip()
                .map(|lip| rules.scale.real(lip.y - start.feet.y));
        }
        let busy = matches!(
            walker.posture,
            Posture::InTheAir(_) | Posture::Climbing(_) | Posture::Rolling(_)
        );
        left |= busy;
        if left && !busy || !left && frame > 90 {
            break;
        }
    }
    let front = edge.feet.xz() + edge.heading * m(edge.ahead_m);
    let past = (walker.feet.xz() - front).dot(edge.heading) > 0.;
    let came_to = match (past, hung_m.is_some(), left) {
        (true, true, _) => Outcome::HangsThenOver,
        (true, false, _) => Outcome::Over,
        (false, true, _) => Outcome::Hangs,
        (false, false, true) => Outcome::Jumps,
        (false, false, false) => Outcome::Nothing,
    };
    Some(Try {
        came_to,
        top_m: edge.top_m + rules.scale.real(edge.feet.y - start.feet.y),
        ends_m: rules.scale.real(walker.feet.y - start.feet.y),
        hung_m,
        refused: refused.unwrap_or_default(),
    })
}

/// As many surveyors as this try the obstacles at once.
const SURVEYORS: usize = 4;

/// A line for the table: where, how high, how pressed and what it came to.
fn row(edge: &Obstacle, keys: Keys, tried: &Try) -> String {
    let [east, up, south] = (edge.feet - Vec3::Y * ROOT).to_array();
    let Obstacle {
        heading, ahead_m, ..
    } = edge;
    let Try {
        came_to,
        top_m,
        ends_m,
        hung_m,
        refused,
    } = tried;
    let lip = hung_m.map_or(String::new(), |lip_m| format!("{lip_m:.2}"));
    let refused = counted(refused.clone());
    format!(
        "{east:.2};{south:.2};{up:.2};{heading};{ahead_m:.2};{top_m:.2};{keys:?};{came_to:?};{ends_m:+.2};{lip};{refused:?}"
    )
}

/// Each way to come at each of these obstacles goes into the table. How many were tried, and those
/// that hung below the chest.
fn try_all(edges: &[Obstacle], surveyor: Walker) -> (usize, Vec<String>) {
    let mut city = OnTheStairs::with(surveyor);
    let mut tries = 0;
    let mut hung = Vec::new();
    for edge in edges {
        for keys in [Keys::Space, Keys::SpaceWhileWalking, Keys::SpaceAtARun] {
            let Some(tried) = press(&mut city, edge, keys) else {
                continue;
            };
            let row = row(edge, keys, &tried);
            println!("LOW;{row}");
            tries += 1;
            if tried.hangs_below_the_chest(&city.rules) {
                hung.push(row);
            }
        }
    }
    (tries, hung)
}

/// Prints a line for each low obstacle of the city and each way to come at it.
#[test]
#[ignore = "walks through the whole installed city with the surveyor"]
fn no_obstacle_below_the_chest_is_hung_from() {
    let mut city = OnTheStairs::open();
    let edges = obstacles(&mut city);
    let surveyor = city.surveyor;
    let share = edges.len().div_ceil(SURVEYORS);
    let (mut tries, mut hung) = (0, Vec::new());
    std::thread::scope(|scope| {
        let surveyors: Vec<_> = edges
            .chunks(share)
            .map(|edges| scope.spawn(move || try_all(edges, surveyor)))
            .collect();
        for one in surveyors {
            let (tried, found) = one.join().expect("a surveyor's tries");
            tries += tried;
            hung.extend(found);
        }
    });
    println!("LOW {tries} tries");
    assert!(tries > 1_000, "only {tries} tries");
    assert!(hung.is_empty(), "{} hang: {hung:#?}", hung.len());
}

/// DIAGNOSIS, not to stay: which limit of the template's search says no at the owner's railings.
#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn which_limit_finds_no_way_over() {
    let mut city = OnTheStairs::open();
    let rules = city.rules;
    let m = |v| rules.scale.metres(v);
    for (east, south, up, heading) in [
        (-29.05, 203.93, 7.57, Vec2::NEG_X),
        (-29.05, 206.5, 7.5, Vec2::NEG_X),
        (-43.05, 200.6, 16.98, Vec2::X),
        (-43.05, 188.6, 20.34, Vec2::X),
        (-42.75, 162.5, 31.15, Vec2::X),
        (-37.75, 190.05, 13.87, Vec2::X),
        (54.5, 83.4, 36., Vec2::NEG_Y),
    ] {
        let place = Vec3::new(east, ROOT + up + 1., south);
        let feet = city.standing_at(place, heading).feet;
        let stone = city.stone_at(feet);
        print_the_stone_ahead(stone, feet, yaw_of(heading), &rules);
        let base = gt_collision::OverLimits {
            lowest_m: m(0.4),
            highest_m: rules.body().height_m * 0.86,
            bent_m: m(1.65),
            thickest_m: m(0.7),
            deepest_m: m(1000.),
            stand: rules.limits(),
        };
        for (name, limits, reach_m) in [
            ("as the game asks", base, 0.8),
            ("reach 1.5", base, 1.5),
            (
                "deepest 3",
                gt_collision::OverLimits {
                    deepest_m: m(3.),
                    ..base
                },
                0.8,
            ),
            (
                "highest 2",
                gt_collision::OverLimits {
                    highest_m: m(2.),
                    ..base
                },
                0.8,
            ),
            (
                "bent 0.8",
                gt_collision::OverLimits {
                    bent_m: m(0.8),
                    ..base
                },
                0.8,
            ),
            (
                "thickest 0.2",
                gt_collision::OverLimits {
                    thickest_m: m(0.2),
                    ..base
                },
                0.8,
            ),
            (
                "thickest 1.5",
                gt_collision::OverLimits {
                    thickest_m: m(1.5),
                    ..base
                },
                0.8,
            ),
            (
                "lowest 0.7",
                gt_collision::OverLimits {
                    lowest_m: m(0.7),
                    ..base
                },
                0.8,
            ),
            (
                "lowest 0.9",
                gt_collision::OverLimits {
                    lowest_m: m(0.9),
                    ..base
                },
                0.8,
            ),
        ] {
            let over = stone.over(feet, heading * m(reach_m), rules.body(), limits);
            println!("LIMIT {east} {south} {name}: {over:?}");
        }
    }
}
