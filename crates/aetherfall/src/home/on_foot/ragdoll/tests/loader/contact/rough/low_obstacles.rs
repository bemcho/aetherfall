//! Owner, 31/12/2026: over an obstacle below the chest the surveyor goes in one movement and never
//! hangs from it by the hands. Every such rail and low wall that a walk through the installed city
//! can reach, from standing, walking and running.
use super::{side_flights::OnTheStairs, *};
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

/// Everywhere a walk from the side stairs leads to, a tile of the city at a time.
fn walked_places(city: &mut OnTheStairs, visit: &mut impl FnMut(&Stone, Vec3)) -> usize {
    let start = city
        .standing_at(Vec3::new(-99.6, ROOT + 18., 74.), Vec2::X)
        .feet;
    let mut seen = BTreeSet::from([spot_of(start)]);
    let mut waiting = BTreeMap::from([(tile_of(start), vec![start])]);
    while let Some((tile, mut here)) = waiting.pop_first() {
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

/// Space before `edge`, W while the hands hold, until the surveyor stands again. What it came to,
/// the end over the start in real metres, and what refused on the picture of the press.
fn press(
    city: &mut OnTheStairs,
    edge: &Obstacle,
    keys: Keys,
) -> Option<(Outcome, f32, Vec<ClimbRefusal>)> {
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
    let (mut hung, mut climbed, mut left) = (false, false, false);
    let mut refused = None;
    for frame in 0..540 {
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
        hung |= matches!(walker.posture, Posture::Climbing(climb) if climb.hanging());
        climbed |= matches!(walker.posture, Posture::Climbing(_));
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
    let result = match (past, hung, left) {
        (true, true, _) => Outcome::HangsThenOver,
        (true, false, _) => Outcome::Over,
        (false, true, _) => Outcome::Hangs,
        (false, false, true) => Outcome::Jumps,
        (false, false, false) => Outcome::Nothing,
    };
    let ends_m = rules.scale.real(walker.feet.y - start.feet.y);
    Some((result, ends_m, refused.unwrap_or_default()))
}

/// Prints a line for each low obstacle of the city and each way to come at it.
#[test]
#[ignore = "walks through the whole installed city with the surveyor"]
fn no_obstacle_below_the_chest_is_hung_from() {
    let mut city = OnTheStairs::open();
    let mut counts = BTreeMap::new();
    for edge in obstacles(&mut city) {
        for keys in [Keys::Space, Keys::SpaceWhileWalking, Keys::SpaceAtARun] {
            let Some((result, ends_m, refused)) = press(&mut city, &edge, keys) else {
                continue;
            };
            let [east, up, south] = (edge.feet - Vec3::Y * ROOT).to_array();
            println!(
                "LOW;{east:.2};{south:.2};{up:.2};{};{:.2};{:.2};{keys:?};{result:?};{ends_m:+.2};{:?}",
                edge.heading,
                edge.ahead_m,
                edge.top_m,
                counted(refused)
            );
            *counts.entry((format!("{keys:?}"), result)).or_insert(0) += 1;
        }
    }
    println!("LOW {counts:#?}");
}
