//! Owner, 31/12/2026: over an obstacle below the chest the surveyor goes in one movement and never
//! hangs from it by the hands. Every such rail and low wall that a walk through the installed city
//! can reach, from standing, walking and running.
use super::{
    side_flights::{BESIDE, OnTheStairs, RAILS},
    *,
};
use crate::home::on_foot::walker::{turn_between, yaw_of};
use std::collections::{BTreeMap, BTreeSet};

/// Places to stand are tried this far apart, in city units.
const APART: f32 = 2.;
/// One of them is walked to in this many strides.
const STRIDES: u16 = 5;
/// Who climbed and stands this far from where they began, in real metres, has crossed something.
const CROSSED_M: f32 = 0.6;
/// Feet no deeper than this under an obstacle's top, in real metres, stand on it.
const ON_TOP_M: f32 = 0.1;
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

/// How somebody comes to an obstacle and presses Space.
#[derive(Clone, Copy, Debug)]
struct Coming {
    keys: Keys,
    /// From the obstacle to the feet at the start, in real metres.
    from_m: f32,
    /// Between the way the surveyor faces and looks at the start and the way straight at it.
    slant_deg: f32,
}

impl Coming {
    /// Straight at it.
    const fn with(keys: Keys) -> Self {
        let from_m = match keys {
            Keys::Space | Keys::SpaceAfterWalkingIn => STANDS_M,
            _ => WALKS_FROM_M,
        };
        Self {
            keys,
            from_m,
            slant_deg: 0.,
        }
    }

    /// Right before it, but facing what stands a quarter turn to one side of it.
    const fn facing_another(slant_deg: f32) -> Self {
        Self {
            slant_deg,
            ..Self::with(Keys::Space)
        }
    }

    fn facing_to(&self, edge: &Obstacle) -> Vec2 {
        Vec2::from_angle(self.slant_deg.to_radians()).rotate(edge.heading)
    }

    /// Nothing but where the surveyor looks says which edge the press means.
    fn names_no_edge(&self) -> bool {
        matches!(self.keys, Keys::Space | Keys::SpaceAfterWalkingIn)
    }

    /// W at a slant into it. The surveyor slides along it, lets go and stands beside it.
    const fn walked_in(slant_deg: f32) -> Self {
        Self {
            slant_deg,
            ..Self::with(Keys::SpaceAfterWalkingIn)
        }
    }
}

/// Every obstacle of the survey is tried in each of these ways.
const EVERY_WAY: [Coming; 4] = [
    Coming::with(Keys::Space),
    Coming::with(Keys::SpaceWhileWalking),
    Coming::with(Keys::SpaceAtARun),
    Coming::walked_in(25.),
];

/// And in these where another edge stands before the surveyor then.
const FACING_ANOTHER: [Coming; 2] = [Coming::facing_another(90.), Coming::facing_another(-90.)];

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
    /// Over an edge beside it in one movement.
    OverAnother,
    Jumps,
    Nothing,
    /// Still climbing at the end of the try, and no hands hold: nobody gets out of that.
    Stuck,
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
    edge_ahead(stone, feet, heading, rules).filter(|edge| edge.top_m <= HIGHEST_M)
}

/// The same up to the height that raised hands reach.
fn edge_ahead(stone: &Stone, feet: Vec3, heading: Vec2, rules: &WalkRules) -> Option<Obstacle> {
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
    Some(Obstacle {
        feet,
        heading,
        ahead_m,
        top_m: rules.scale.real(top - feet.y),
    })
}

/// What one looks for before somebody who stands there and faces that way.
type Look = fn(&Stone, Vec3, Vec2, &WalkRules) -> Option<Obstacle>;

/// The obstacles of the city, one for each stretch, heading and level.
fn obstacles(city: &mut OnTheStairs, look: Look) -> Vec<Obstacle> {
    let rules = city.rules;
    let mut found = BTreeMap::new();
    let places = walked_places(city, &mut |stone, feet| {
        for (side, heading) in WAYS.into_iter().enumerate() {
            let Some(edge) = look(stone, feet, heading, &rules) else {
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
    /// From the obstacle's near face on to the end of the try, in real metres.
    past_m: f32,
    /// The lip the hands hung from, over the ground the surveyor left. It can lie behind and above
    /// the obstacle's edge.
    hung_m: Option<f32>,
    /// From where the surveyor looked at the press to the way of the climb, where there was one.
    aside_deg: Option<f32>,
    /// From the ground at the press down to the end, in real metres.
    fell_m: f32,
    /// What refused on the picture of the press.
    refused: Vec<ClimbRefusal>,
    /// What let a lip be that the jump after it met.
    in_the_air: Vec<ClimbRefusal>,
}

/// A lip farther than this beside the facing is not the one the surveyor looks at.
const FACED_DEG: f32 = 60.;
/// What rounding leaves of an angle and of a fall.
const ROUNDED_DEG: f32 = 0.1;
const ROUNDED_M: f32 = 0.01;

impl Try {
    /// Over an edge that the surveyor did not look at, and far down behind it. Whoever hung from it
    /// first chose to go on.
    fn is_thrown_aside(&self, rules: &WalkRules) -> bool {
        self.hung_m.is_none()
            && self
                .aside_deg
                .is_some_and(|deg| deg > FACED_DEG + ROUNDED_DEG)
            && self.fell_m > rules.jump.deepest_fall_m + ROUNDED_M
    }

    fn hangs_below_the_chest(&self, rules: &WalkRules) -> bool {
        let chest_m = rules.scale.real(rules.body().height_m) * rules.climb.chest_share;
        self.hung_m.is_some_and(|lip_m| lip_m < chest_m)
    }
}

/// Where the surveyor stands so far before `edge`, in real metres. Nothing where no one can.
fn stands_before(city: &mut OnTheStairs, edge: &Obstacle, from_m: f32) -> Option<Vec3> {
    let rules = city.rules;
    let m = |v| rules.scale.metres(v);
    let place = edge.feet + (edge.heading * m(edge.ahead_m - from_m)).extend(0.).xzy();
    let stone = city.stone_at(place);
    let (ground, _) = stone.floor(place, m(0.5), m(0.5))?;
    let limits = rules.limits();
    let stood = stone.step(place.with_y(ground), Vec2::ZERO, rules.body(), limits);
    let can_stand = !stood.blocked
        && stone.is_clear(stood.feet, rules.body())
        && !stone.is_in_deep_water(stood.feet, limits);
    can_stand.then_some(stood.feet)
}

/// Whether another edge than `edge` is before who comes at it like this.
fn faces_another(city: &mut OnTheStairs, edge: &Obstacle, coming: &Coming) -> bool {
    let rules = city.rules;
    stands_before(city, edge, coming.from_m).is_some_and(|feet| {
        obstacle_ahead(city.stone_at(feet), feet, coming.facing_to(edge), &rules).is_some()
    })
}

/// Space before `edge`, W while the hands hold, until the surveyor stands again. Nothing where no
/// one can stand to try it.
fn press(city: &mut OnTheStairs, edge: &Obstacle, coming: Coming) -> Option<Try> {
    let Coming { keys, from_m, .. } = coming;
    let rules = city.rules;
    let m = |v| rules.scale.metres(v);
    let start = Walker {
        feet: stands_before(city, edge, from_m)?,
        facing: yaw_of(coming.facing_to(edge)),
        ..city.surveyor
    };
    let (mut walker, yaw) = (start, start.facing);
    let (mut hung_m, mut left) = (None, false);
    let (mut climbed_from, mut aside_deg) = (None, None);
    let (mut ground, mut looked) = (start.feet.y, start.facing);
    let (mut refused, mut in_the_air) = (None, Vec::new());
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
        if walker.posture == Posture::Standing {
            (ground, looked) = (walker.feet.y, walker.facing);
        }
        city.step(&mut walker, steering, yaw, FRAME_S);
        if steering.jumps {
            refused = Some(take_refusals());
        } else if left {
            in_the_air.extend(take_refusals().into_iter().filter(|why| {
                matches!(
                    why,
                    ClimbRefusal::NotTowardsIt { .. }
                        | ClimbRefusal::NoPull { .. }
                        | ClimbRefusal::FarFallAside { .. }
                )
            }));
        }
        if let Posture::Climbing(climb) = walker.posture {
            climbed_from.get_or_insert(climb.from);
            aside_deg.get_or_insert_with(|| {
                let turn = turn_between(looked, yaw_of(climb.forward.xz()));
                turn.abs().to_degrees()
            });
            if climb.hanging() {
                hung_m = climb.held_lip().map(|lip| rules.scale.real(lip.y - ground));
            }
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
    let top_m = edge.top_m + rules.scale.real(edge.feet.y - start.feet.y);
    let ends_m = rules.scale.real(walker.feet.y - start.feet.y);
    let front = edge.feet.xz() + edge.heading * m(edge.ahead_m);
    let past_m = rules
        .scale
        .real((walker.feet.xz() - front).dot(edge.heading));
    let on_top = top_m > LOWEST_M && ends_m > top_m - ON_TOP_M;
    let crossed = climbed_from.is_some_and(|from: Vec3| {
        rules.scale.real(from.xz().distance(walker.feet.xz())) > CROSSED_M
    });
    let stuck = matches!(walker.posture, Posture::Climbing(climb) if !climb.hanging());
    let came_to = match (past_m > 0. || on_top, hung_m.is_some(), left) {
        _ if stuck => Outcome::Stuck,
        (true, true, _) => Outcome::HangsThenOver,
        (true, false, _) => Outcome::Over,
        (false, true, _) => Outcome::Hangs,
        (false, false, _) if crossed => Outcome::OverAnother,
        (false, false, true) => Outcome::Jumps,
        (false, false, false) => Outcome::Nothing,
    };
    Some(Try {
        came_to,
        top_m,
        ends_m,
        past_m,
        hung_m,
        aside_deg,
        fell_m: rules.scale.real(ground - walker.feet.y),
        refused: refused.unwrap_or_default(),
        in_the_air,
    })
}

/// As many surveyors as this try the obstacles at once.
const SURVEYORS: usize = 4;

/// A line for the table: where, how high, how pressed and what it came to.
fn row(edge: &Obstacle, coming: Coming, tried: &Try) -> String {
    let [east, up, south] = (edge.feet - Vec3::Y * ROOT).to_array();
    let Obstacle {
        heading, ahead_m, ..
    } = edge;
    let Coming {
        keys, slant_deg, ..
    } = coming;
    let Try {
        came_to,
        top_m,
        ends_m,
        past_m,
        hung_m,
        aside_deg,
        fell_m,
        refused,
        in_the_air,
    } = tried;
    let lip = hung_m.map_or(String::new(), |lip_m| format!("{lip_m:.2}"));
    let aside = aside_deg.map_or(String::new(), |deg| format!("{deg:.0}"));
    let [refused, in_the_air] = [refused, in_the_air].map(|whys| counted(whys.clone()));
    format!(
        "{east:.2};{south:.2};{up:.2};{heading};{ahead_m:.2};{top_m:.2};{keys:?};{came_to:?};{ends_m:+.2};{lip};{refused:?};{in_the_air:?};{slant_deg};{aside};{fell_m:.2};{past_m:.2}"
    )
}

/// What the whole survey, or one surveyor's part of it, came to.
#[derive(Default)]
struct Survey {
    tries: usize,
    /// The rows of those that hung below the chest, and of those that never came out of the climb.
    hung: Vec<String>,
    stuck: Vec<String>,
    /// Of those that fell far down over an edge nobody named.
    thrown: Vec<String>,
}

impl Survey {
    fn add(&mut self, part: Self) {
        self.tries += part.tries;
        self.hung.extend(part.hung);
        self.stuck.extend(part.stuck);
        self.thrown.extend(part.thrown);
    }
}

/// Each way to come at each of these obstacles goes into the table.
fn try_all(edges: &[Obstacle], surveyor: Walker) -> Survey {
    let mut city = OnTheStairs::with(surveyor);
    let mut survey = Survey::default();
    for edge in edges {
        let mut ways = EVERY_WAY.to_vec();
        ways.extend(
            FACING_ANOTHER
                .iter()
                .filter(|way| faces_another(&mut city, edge, way)),
        );
        for coming in ways {
            let Some(tried) = press(&mut city, edge, coming) else {
                continue;
            };
            let row = row(edge, coming, &tried);
            println!("LOW;{row}");
            survey.tries += 1;
            if coming.names_no_edge() && tried.is_thrown_aside(&city.rules) {
                survey.thrown.push(row.clone());
            }
            if tried.came_to == Outcome::Stuck {
                survey.stuck.push(row);
            } else if tried.hangs_below_the_chest(&city.rules) {
                survey.hung.push(row);
            }
        }
    }
    survey
}

/// Where somebody stayed in the movement for good on 01/01/2027: east, height over the root and south
/// of the feet before the obstacle, where to, and the keys. On the walk to the hold at the first four,
/// before the fitted clip lifted them at the next three, and pulling up from a hang at the last two.
const FROZE: [(Vec3, Vec2, Keys); 9] = [
    (
        Vec3::new(-307.64, 9.40, 67.62),
        Vec2::Y,
        Keys::SpaceWhileWalking,
    ),
    (Vec3::new(-217.64, -5.69, 305.62), Vec2::Y, Keys::Space),
    (
        Vec3::new(-417.64, -3.27, 191.62),
        Vec2::NEG_Y,
        Keys::SpaceWhileWalking,
    ),
    (
        Vec3::new(-417.64, -3.27, 191.62),
        Vec2::NEG_Y,
        Keys::SpaceAtARun,
    ),
    (
        Vec3::new(77.05, 9.65, 164.50),
        Vec2::NEG_X,
        Keys::SpaceWhileWalking,
    ),
    (
        Vec3::new(304.36, 6.30, -2.38),
        Vec2::NEG_Y,
        Keys::SpaceWhileWalking,
    ),
    (
        Vec3::new(55.05, 9.53, 158.50),
        Vec2::X,
        Keys::SpaceWhileWalking,
    ),
    (Vec3::new(-213.64, 9.76, 55.62), Vec2::Y, Keys::Space),
    (Vec3::new(212.36, 4.62, -78.38), Vec2::Y, Keys::SpaceAtARun),
];

/// The survey wrote its places down to the nearest centimetre of the city. Each is tried this far to
/// either side too.
const ROUNDED: [f32; 5] = [0., -0.003, 0.003, -0.006, 0.006];

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn nobody_freezes_again_where_someone_did() {
    let mut city = OnTheStairs::open();
    let rules = city.rules;
    let mut stuck = Vec::new();
    for (place, heading, keys) in FROZE {
        let mut came_to = BTreeMap::new();
        for (east, south) in ROUNDED.into_iter().flat_map(|x| ROUNDED.map(|z| (x, z))) {
            let place = place + Vec3::new(east, ROOT + 0.5, south);
            let feet = city.standing_at(place, heading).feet;
            let Some(edge) = obstacle_ahead(city.stone_at(feet), feet, heading, &rules) else {
                continue;
            };
            let coming = Coming::with(keys);
            let Some(tried) = press(&mut city, &edge, coming) else {
                continue;
            };
            *came_to.entry(tried.came_to).or_insert(0) += 1;
            let row = row(&edge, coming, &tried);
            println!("LOW;{row}");
            if tried.came_to == Outcome::Stuck {
                stuck.push(row);
            }
        }
        println!("PLACE {place} {keys:?}: {came_to:?}");
        assert!(!came_to.is_empty(), "nobody can stand at {place}");
    }
    assert!(stuck.is_empty(), "{} are stuck: {stuck:#?}", stuck.len());
}

/// Lead, 01/01/2027: east, height over the root and south of the feet, and where the railing is. The
/// owner's own on its low wall, the first landing of the west side stairs, and the hand rail of a
/// flight, high enough up it that nobody slides past its end.
const WALKED_INTO: [(Vec3, Vec2); 3] = [
    (Vec3::new(-29.05, 7.5, 206.5), Vec2::NEG_X),
    (Vec3::new(-39.05, 16.79, 203.), Vec2::X),
    (Vec3::new(-43.05, 18.1, 197.), Vec2::X),
];

/// From straight at a railing to nearly along it, to either side.
const SLANTS_DEG: [f32; 5] = [10., 25., 45., 65., 80.];

/// The railing at one of these places.
fn railing_at(city: &mut OnTheStairs, (place, heading): (Vec3, Vec2)) -> Obstacle {
    let feet = city
        .standing_at(place + Vec3::Y * (ROOT + 0.5), heading)
        .feet;
    let rules = city.rules;
    obstacle_ahead(city.stone_at(feet), feet, heading, &rules)
        .unwrap_or_else(|| panic!("no railing toward {heading} from {place}, feet at {feet}"))
}

/// In the corner of the landing the railing ahead may come before the one they walked into.
#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn who_walked_into_a_railing_and_let_go_gets_over_it_with_space() {
    let mut city = OnTheStairs::open();
    let mut failures = Vec::new();
    for place in WALKED_INTO {
        let edge = railing_at(&mut city, place);
        for slant_deg in SLANTS_DEG.into_iter().flat_map(|slant| [slant, -slant]) {
            let coming = Coming::walked_in(slant_deg);
            let tried = press(&mut city, &edge, coming).expect("room to stand there");
            let row = row(&edge, coming, &tried);
            println!("LOW {slant_deg} degrees;{row}");
            if !matches!(tried.came_to, Outcome::Over | Outcome::OverAnother) {
                failures.push(format!("{slant_deg} degrees: {row}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}: {failures:#?}", failures.len());
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn who_runs_along_the_owners_railing_only_jumps() {
    let mut city = OnTheStairs::open();
    let edge = railing_at(&mut city, WALKED_INTO[0]);
    for slant_deg in [90., -90.] {
        let along = Coming {
            slant_deg,
            from_m: STANDS_M,
            ..Coming::with(Keys::SpaceAtARun)
        };
        let tried = press(&mut city, &edge, along).expect("room to stand there");
        let row = row(&edge, along, &tried);
        assert_eq!(tried.came_to, Outcome::Jumps, "{slant_deg} degrees: {row}");
    }
}

/// Review 3, 01/01/2027: east, height over the root and south of the feet before an edge that is
/// refused, and where it is. Space led over another edge there, 6.42 and twice 4.08 m down.
const REFUSED_AHEAD: [(Vec3, Vec2); 3] = [
    (Vec3::new(80.5, 27.17, 69.4), Vec2::NEG_Y),
    (Vec3::new(-45.05, 21.8, 168.6), Vec2::Y),
    (Vec3::new(49.05, 21.8, 168.6), Vec2::Y),
];

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn a_refused_edge_ahead_throws_nobody_far_down_over_the_one_beside() {
    let mut city = OnTheStairs::open();
    let mut failures = Vec::new();
    for place in REFUSED_AHEAD {
        let edge = railing_at(&mut city, place);
        for coming in [Coming::with(Keys::Space), Coming::walked_in(25.)] {
            let tried = press(&mut city, &edge, coming).expect("room to stand there");
            let row = row(&edge, coming, &tried);
            println!("LOW;{row}");
            if tried.is_thrown_aside(&city.rules) {
                failures.push(row);
            }
        }
    }
    assert!(failures.is_empty(), "{}: {failures:#?}", failures.len());
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn space_at_the_refused_edge_over_the_deepest_fall_is_a_hop_on_the_spot() {
    let mut city = OnTheStairs::open();
    let edge = railing_at(&mut city, REFUSED_AHEAD[0]);
    let coming = Coming::with(Keys::Space);
    let tried = press(&mut city, &edge, coming).expect("room to stand there");
    let row = row(&edge, coming, &tried);
    assert_eq!(tried.came_to, Outcome::Jumps, "{row}");
    assert!(tried.ends_m.abs() < ROUNDED_M, "{row}");
}

/// Steps up to a lip of 1.42 m before the Weigh House, 2.2 units south of the box where its rooms answer: east, height
/// over the root and south of the feet, and where its edge is.
const BESIDE_THE_ROOMS: (Vec3, Vec2) = (Vec3::new(22.5, 57., -0.6), Vec2::X);

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn the_edge_beside_the_house_with_rooms_is_gone_over() {
    let mut city = OnTheStairs::open();
    let edge = railing_at(&mut city, BESIDE_THE_ROOMS);
    for keys in [Keys::Space, Keys::SpaceWhileWalking, Keys::SpaceAtARun] {
        let coming = Coming::with(keys);
        let tried = press(&mut city, &edge, coming).expect("room to stand there");
        let row = row(&edge, coming, &tried);
        println!("LOW;{row}");
        assert!(is_gone_over(&tried), "{row}");
    }
}

const fn is_gone_over(tried: &Try) -> bool {
    matches!(tried.came_to, Outcome::Over | Outcome::HangsThenOver)
}

/// The low walls that run from the lanterns to the front of the Weigh House: between the faces of each, east.
const RAILS_TO_THE_HOUSE: [[f32; 2]; 2] = [[25.6, 27.2], [-23.2, -21.6]];
/// From the side doors to the lanterns, south. Nearer to the doors a climbing body, 1.95 to each side,
/// would reach behind the glass or under their frames.
const RAIL_ENDS: [f32; 2] = [-7.15, -0.9];
/// A pull asks for the cell past its landing too, and the right rail's lies over the edge of one.
const PAST_THE_LANDING: f32 = 9.;
/// In city units.
const ALONG_THE_RAIL: f32 = 0.25;

/// Played by the lead, 01/01/2027: of one rail only the last half metre was gone over.
#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn the_rails_to_the_side_doors_are_gone_over_everywhere_and_from_both_sides() {
    let mut city = OnTheStairs::open();
    let [from, to] = RAIL_ENDS;
    let places = ((to - from) / ALONG_THE_RAIL).round() as u16;
    let (mut tries, mut failures) = (0, Vec::new());
    for [west, east] in RAILS_TO_THE_HOUSE {
        for far in [west - PAST_THE_LANDING, east + PAST_THE_LANDING] {
            city.stone_at(Vec3::new(far, 57. + ROOT, to));
        }
        let depth_m = city.rules.scale.real(east - west);
        for n in 0..=places {
            let south = f32::from(n).mul_add(ALONG_THE_RAIL, from);
            for (side, heading) in [(west - 1.6, Vec2::X), (east + 1.6, Vec2::NEG_X)] {
                let edge = railing_at(&mut city, (Vec3::new(side, 57., south), heading));
                for keys in [Keys::Space, Keys::SpaceWhileWalking] {
                    let coming = Coming::with(keys);
                    let tried = press(&mut city, &edge, coming).expect("room to stand there");
                    let row = row(&edge, coming, &tried);
                    println!("LOW;{row}");
                    if !is_gone_over(&tried) || tried.past_m < depth_m {
                        failures.push(row);
                    }
                }
                tries += 2;
            }
        }
    }
    println!("LOW {tries} tries, {} not over", failures.len());
    assert!(failures.is_empty(), "{}: {failures:#?}", failures.len());
}

/// Somebody at `place`, in city units over the root, if there is room to stand.
fn somebody_at(surveyor: Walker, stone: &Stone, place: Vec3, heading: Vec2) -> Option<Walker> {
    let rules = WalkRules::trial();
    let (ground, _) = stone.floor(place + Vec3::Y * (ROOT + 0.5), 0., 1.)?;
    let feet = (place + Vec3::Y * ROOT).with_y(ground);
    stone.is_clear(feet, rules.body()).then(|| Walker {
        feet,
        facing: yaw_of(heading),
        ..surveyor
    })
}

/// One picture with these keys on stone that nobody reads on.
fn step_on(stone: &Stone, walker: &mut Walker, steering: Steering, yaw: f32) {
    let rules = WalkRules::trial();
    walker.follow_keys(steering, yaw, stone, &rules);
    let way = walker.pace(steering, yaw, ANY_VELOCITY, &rules, FRAME_S);
    walker.step(stone, way, &rules, FRAME_S);
    walker.settle(FRAME_S);
}

/// Whether these keys start a climb within two seconds, and how somebody stands or hangs then.
fn is_lifted(stone: &Stone, mut walker: Walker, keys: Keys) -> (bool, Posture) {
    let yaw = walker.facing;
    let mut lifted = false;
    for frame in 0..120 {
        step_on(stone, &mut walker, keys.at(frame), yaw);
        lifted |= matches!(walker.posture, Posture::Climbing(_));
    }
    (lifted, walker.posture)
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn before_the_file_of_the_rooms_is_read_the_rail_is_refused_and_nobody_sticks_in_it() {
    let mut city = OnTheStairs::open();
    let surveyor = city.surveyor;
    let mut tries = 0;
    for [west, east] in RAILS_TO_THE_HOUSE {
        for south in [-7., -5., -4.] {
            for (side, heading) in [(west - 1.2, Vec2::X), (east + 1.2, Vec2::NEG_X)] {
                let place = Vec3::new(side, 57., south);
                let start = somebody_at(
                    surveyor,
                    city.stone_at(place + Vec3::Y * ROOT),
                    place,
                    heading,
                )
                .expect("room to stand");
                let mut ground = installed_ground();
                hold(&mut ground, start.feet);
                ground.let_go_of_the_stone_at(start.feet);
                let stone = Stone::City(ground);
                for keys in [Keys::Space, Keys::SpaceWhileWalking] {
                    let (lifted, posture) = is_lifted(&stone, start, keys);
                    assert!(!lifted, "{place} {keys:?}");
                    assert_eq!(posture, Posture::Standing, "{place} {keys:?}");
                    tries += 1;
                }
            }
        }
    }
    println!("LOW {tries} tries without the rooms");
}

/// In the review, 01/01/2027: nothing was read on while the hands held, so W never pulled up.
#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn who_hangs_before_the_cell_past_the_landing_is_read_gets_over_once_it_is() {
    let mut city = OnTheStairs::open();
    let [west, east] = RAILS_TO_THE_HOUSE[0];
    let edge = railing_at(&mut city, (Vec3::new(west - 1.6, 57., -6.4), Vec2::X));
    let mut walker = Walker {
        feet: stands_before(&mut city, &edge, WALKS_FROM_M).expect("room to stand there"),
        facing: yaw_of(Vec2::X),
        ..city.surveyor
    };
    let (rules, yaw) = (city.rules, walker.facing);
    let mut ground = installed_ground();
    hold(&mut ground, walker.feet);
    // Of the same cell, but south of the box where the rooms answer.
    let past_the_landing = Vec3::new(east + PAST_THE_LANDING, walker.feet.y, RAIL_ENDS[1]);
    ground.let_go_of_the_stone_at(past_the_landing);
    let mut stone = Stone::City(ground);
    let hangs =
        |walker: &Walker| matches!(walker.posture, Posture::Climbing(climb) if climb.hanging());
    let pulls = Steering {
        forward: 1.,
        ..default()
    };
    for frame in 0..LONGEST {
        let has_left = matches!(walker.posture, Posture::InTheAir(_) | Posture::Climbing(_));
        let steering = match (has_left, hangs(&walker)) {
            (false, _) => Keys::SpaceWhileWalking.at(frame),
            (true, false) => Steering::default(),
            (true, true) => pulls,
        };
        step_on(&stone, &mut walker, steering, yaw);
    }
    assert!(
        hangs(&walker),
        "pulled over stone that nobody knows: {walker:?}"
    );

    let start = Instant::now();
    while walker.posture != Posture::Standing {
        assert!(start.elapsed().as_secs() < 30, "hangs for good: {walker:?}");
        stone.hold_around(&walker, &rules);
        step_on(&stone, &mut walker, pulls, yaw);
        std::thread::yield_now();
    }

    assert!(walker.feet.x > east, "{walker:?}");
}

/// The route of a climb was checked on the stone held at takeoff, so that stone stays until its end.
#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn no_stone_is_read_on_while_the_body_goes_over_the_rail() {
    let mut city = OnTheStairs::open();
    let [west, _] = RAILS_TO_THE_HOUSE[0];
    let edge = railing_at(&mut city, (Vec3::new(west - 1.6, 57., -3.), Vec2::X));
    let mut walker = Walker {
        feet: stands_before(&mut city, &edge, STANDS_M).expect("room to stand there"),
        facing: yaw_of(Vec2::X),
        ..city.surveyor
    };
    let (rules, yaw) = (city.rules, walker.facing);
    let mut ground = installed_ground();
    hold(&mut ground, walker.feet);
    let mut stone = Stone::City(ground);
    let mut frames = 0..LONGEST;
    while !walker.is_on_a_checked_way() {
        let frame = frames.next().expect("Space lifts nobody over the rail");
        step_on(&stone, &mut walker, Keys::Space.at(frame), yaw);
    }
    let Stone::City(ground) = &mut stone else {
        unreachable!("it was made of a city's ground");
    };
    ground.finish_reading();
    ground.let_go_of_the_stone_at(walker.feet + Vec3::Z * ground.cell_units());

    while walker.is_on_a_checked_way() {
        frames.next().expect("the climb never ends");
        stone.hold_around(&walker, &rules);
        assert!(!is_reading(&stone), "during the climb: {walker:?}");
        step_on(&stone, &mut walker, Steering::default(), yaw);
    }
    stone.hold_around(&walker, &rules);
    assert!(is_reading(&stone), "nobody reads on after the climb");
}

fn is_reading(stone: &Stone) -> bool {
    matches!(stone, Stone::City(ground) if ground.is_reading())
}

/// The gateway of the Weigh House, east, and its glass, south.
const GATEWAY: [f32; 2] = [-8., 12.];
const GLASS: f32 = -9.2;

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn at_the_open_gateway_nobody_is_lifted_over_anything() {
    let mut city = OnTheStairs::open();
    let surveyor = city.surveyor;
    let [west, east] = GATEWAY;
    let mut tries = 0;
    for n in 0..=((east - west) / 0.5) as u16 {
        for from_the_glass in [-2.4, -1.2, 1.2, 2.4] {
            let place = Vec3::new(f32::from(n).mul_add(0.5, west), 57., GLASS + from_the_glass);
            let stone = city.stone_at(place + Vec3::Y * ROOT);
            for heading in WAYS {
                let Some(start) = somebody_at(surveyor, stone, place, heading) else {
                    continue;
                };
                for keys in [Keys::Space, Keys::SpaceWhileWalking, Keys::SpaceAtARun] {
                    let (lifted, _) = is_lifted(stone, start, keys);
                    assert!(!lifted, "{place} toward {heading} {keys:?}");
                    tries += 1;
                }
            }
        }
    }
    println!("LOW {tries} tries at the gateway");
    assert!(tries > 500, "{tries}");
}

/// An edge from the chest up with a far fall close behind it.
fn high_edge_over_a_far_fall(
    stone: &Stone,
    feet: Vec3,
    heading: Vec2,
    rules: &WalkRules,
) -> Option<Obstacle> {
    const BEHIND_M: [f32; 3] = [0.5, 0.75, 1.];
    let m = |v| rules.scale.metres(v);
    let chest_m = rules.scale.real(rules.body().height_m) * rules.climb.chest_share;
    edge_ahead(stone, feet, heading, rules).filter(|edge| {
        edge.top_m >= chest_m
            && BEHIND_M.iter().all(|behind_m| {
                let way = (heading * m(edge.ahead_m + behind_m)).extend(0.).xzy();
                let top = feet + way + Vec3::Y * m(edge.top_m);
                let down = m(edge.top_m + rules.jump.deepest_fall_m);
                stone.floor(top, m(0.1), down).is_none()
            })
    })
}

/// What three seconds of Space, held from the jump, came to.
struct HeldSpace {
    hangs: bool,
    /// Down from the start, in real metres.
    fell_m: f32,
    /// From the facing to the way of the climb, where there was one.
    aside_deg: Option<f32>,
}

fn hold_space(city: &mut OnTheStairs, feet: Vec3, facing: Vec2) -> HeldSpace {
    const HELD_S: f32 = 3.;
    let yaw = yaw_of(facing);
    let mut walker = Walker {
        feet,
        facing: yaw,
        ..city.surveyor
    };
    let mut aside_deg = None;
    for frame in 0..(HELD_S / FRAME_S) as u32 {
        let jumps = frame == 0;
        walker.balance.climbing.read(true, jumps, true);
        let keys = Steering { jumps, ..default() };
        city.step(&mut walker, keys, yaw, FRAME_S);
        if let Posture::Climbing(climb) = walker.posture {
            aside_deg.get_or_insert_with(|| {
                let turn = turn_between(yaw, yaw_of(climb.forward.xz()));
                turn.abs().to_degrees()
            });
        }
    }
    HeldSpace {
        hangs: matches!(walker.posture, Posture::Climbing(climb) if climb.hanging()),
        fell_m: city.rules.scale.real(feet.y - walker.feet.y),
        aside_deg,
    }
}

/// Who faces along such an edge and keeps Space held from the jump hangs there at most. Prints
/// where the hands hold.
#[test]
#[ignore = "walks through the whole installed city with the surveyor"]
fn space_held_beside_a_high_edge_throws_nobody_far_down() {
    let mut city = OnTheStairs::open();
    let deepest_m = city.rules.jump.deepest_fall_m + ROUNDED_M;
    let (mut hung, mut thrown) = (0, Vec::new());
    for edge in obstacles(&mut city, high_edge_over_a_far_fall) {
        let Some(feet) = stands_before(&mut city, &edge, STANDS_M) else {
            continue;
        };
        for along in [edge.heading.perp(), -edge.heading.perp()] {
            let HeldSpace {
                hangs,
                fell_m,
                aside_deg,
            } = hold_space(&mut city, feet, along);
            let place = feet - Vec3::Y * ROOT;
            let Obstacle { heading, top_m, .. } = edge;
            let row = format!("{place} edge to {heading}, {top_m:.2} m, facing {along}");
            if hangs {
                println!("LOW hangs at {row}");
                hung += 1;
            }
            if fell_m > deepest_m {
                println!("LOW fell {fell_m:.2} m, {aside_deg:?} degrees aside, at {row}");
                if aside_deg.is_none_or(|deg| deg > FACED_DEG + ROUNDED_DEG) {
                    thrown.push(row);
                }
            }
        }
    }
    println!("LOW {hung} hang");
    assert!(
        thrown.is_empty(),
        "{} are thrown: {thrown:#?}",
        thrown.len()
    );
    assert!(hung > 0, "no such edge was held");
}

/// Prints a line for each low obstacle of the city and each way to come at it.
#[test]
#[ignore = "walks through the whole installed city with the surveyor"]
fn no_obstacle_below_the_chest_is_hung_from_or_freezes_anybody() {
    let mut city = OnTheStairs::open();
    let edges = obstacles(&mut city, obstacle_ahead);
    let surveyor = city.surveyor;
    let share = edges.len().div_ceil(SURVEYORS);
    let mut survey = Survey::default();
    std::thread::scope(|scope| {
        let surveyors: Vec<_> = edges
            .chunks(share)
            .map(|edges| scope.spawn(move || try_all(edges, surveyor)))
            .collect();
        for one in surveyors {
            survey.add(one.join().expect("a surveyor's tries"));
        }
    });
    let Survey {
        tries,
        hung,
        stuck,
        thrown,
    } = survey;
    println!("LOW {tries} tries");
    assert!(tries > 1_000, "only {tries} tries");
    assert!(stuck.is_empty(), "{} are stuck: {stuck:#?}", stuck.len());
    assert!(hung.is_empty(), "{} hang: {hung:#?}", hung.len());
    assert!(
        thrown.is_empty(),
        "{} are thrown: {thrown:#?}",
        thrown.len()
    );
}
