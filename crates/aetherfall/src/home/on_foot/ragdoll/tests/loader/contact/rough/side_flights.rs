//! The railing beside the side flights and the east flight. Its hand rail is one real metre over
//! the steps. The surveyor walks beside it, goes over it with Space and lands behind it.
use super::*;
use crate::home::on_foot::walker::yaw_of;

mod by_the_lanterns;

/// One sloping stretch of the railing, along the top of its kerb, in city units over the root.
pub(super) struct Rail {
    name: &'static str,
    low: Vec3,
    high: Vec3,
    /// From the railing to the steps beside it: east and south.
    steps: Vec2,
}

const fn rail(name: &'static str, low: [f32; 3], high: [f32; 3], steps: Vec2) -> Rail {
    Rail {
        name,
        low: Vec3::from_array(low),
        high: Vec3::from_array(high),
        steps,
    }
}

#[rustfmt::skip]
pub(super) const RAILS: [Rail; 34] = [
    rail("1-1", [-106., 17.96, 66.3], [-90., 22.91, 66.3], Vec2::Y),
    rail("3-1", [-70., 31.48, 66.3], [-54., 36.43, 66.3], Vec2::Y),
    rail("4-0", [-106., 17.96, 71.5], [-90., 22.91, 71.5], Vec2::NEG_Y),
    rail("5-0", [-70., 31.48, 71.5], [-54., 36.43, 71.5], Vec2::NEG_Y),
    rail("6-1", [-94., 14.33, 76.5], [-105.9, 17.93, 76.5], Vec2::NEG_Y),
    rail("7-1", [-58., 27.86, 76.5], [-69.9, 31.45, 76.5], Vec2::NEG_Y),
    rail("8-1", [-110., 9.38, 81.7], [-94., 14.33, 81.7], Vec2::NEG_Y),
    rail("10-1", [-74., 22.91, 81.7], [-58., 27.85, 81.7], Vec2::NEG_Y),
    rail("24-1", [-46.2, 31.31, 163.1], [-46.2, 36.4, 146.1], Vec2::X),
    rail("26-1", [-46.2, 17.22, 201.1], [-46.2, 22.2, 183.1], Vec2::X),
    rail("28-0", [-41.5, 31.31, 163.], [-41.5, 36.43, 146.], Vec2::NEG_X),
    rail("29-0", [-41.5, 17.22, 201.], [-41.5, 22.23, 183.], Vec2::NEG_X),
    rail("30-0", [-36.5, 27.35, 150.], [-36.5, 31.31, 163.], Vec2::NEG_X),
    rail("31-0", [-36.5, 13.34, 187.], [-36.5, 17.22, 201.1], Vec2::NEG_X),
    rail("33-1", [-31.8, 22.23, 167.1], [-31.8, 27.32, 150.1], Vec2::NEG_X),
    rail("35-1", [-31.8, 8.42, 204.77], [-31.8, 13.31, 187.1], Vec2::NEG_X),
    rail("37-1", [35.8, 22.23, 167.1], [35.8, 27.32, 150.1], Vec2::X),
    rail("39-1", [35.8, 8.42, 204.77], [35.8, 13.31, 187.1], Vec2::X),
    rail("40-0", [40.5, 27.35, 150.], [40.5, 31.31, 163.], Vec2::X),
    rail("41-0", [41.35, 13.34, 187.], [41.35, 17.22, 201.1], Vec2::X),
    rail("42-0", [45.5, 31.31, 163.], [45.5, 36.43, 146.], Vec2::X),
    rail("43-0", [45.5, 17.22, 201.], [45.5, 22.23, 183.], Vec2::X),
    rail("44-1", [50.2, 31.31, 163.1], [50.2, 36.4, 146.1], Vec2::NEG_X),
    rail("46-1", [50.2, 17.22, 201.1], [50.2, 22.2, 183.1], Vec2::NEG_X),
    rail("east 62-0", [82.75, 26.99, 66.25], [54., 36.72, 66.25], Vec2::Y),
    rail("east 62-4", [92.75, 20.49, 96.9], [92.75, 26.89, 78.05], Vec2::NEG_X),
    rail("east 63-0", [95.05, 19.8, 97.25], [93.1, 20.44, 97.25], Vec2::Y),
    rail("east 63-3", [96.25, 13.71, 77.95], [96.25, 19.78, 95.95], Vec2::X),
    rail("east 63-6", [118., 8.98, 70.25], [104.03, 13.7, 70.25], Vec2::Y),
    rail("east 64-0", [82.75, 26.99, 81.75], [54., 36.72, 81.75], Vec2::NEG_Y),
    rail("east 64-3", [85.25, 20.48, 97.05], [85.25, 26.91, 77.75], Vec2::X),
    rail("east 64-6", [95.05, 19.8, 104.75], [93.05, 20.46, 104.75], Vec2::NEG_Y),
    rail("east 64-9", [103.75, 13.72, 78.1], [103.75, 19.78, 95.95], Vec2::NEG_X),
    rail("east 65-0", [118., 8.98, 77.75], [104.1, 13.68, 77.75], Vec2::NEG_Y),
];

/// From the middle of the railing to the middle of who walks beside it. The body and half a post
/// are 1.12 wide together.
pub(super) const BESIDE: f32 = 1.25;

/// The same where a run begins.
const RUN_UP: f32 = 3.5;

/// How far from the ends of a railing the walk begins and stops. East 62-0 and 64-0 turn across the
/// way at their feet. At the feet of 35-1 and 39-1 the front of the forecourt wall juts into it.
const FROM_THE_END: f32 = 1.3;

/// A railing, and how far up it something happens with Space from standing and with Space at a run.
type Shares<'a> = (&'static str, &'a [f32], &'a [f32]);

/// Where the hands do not take the surveyor over: how far up the railing, with Space from standing
/// and with Space at a run. Nobody gets over five railings. A wall stands 0.1 real metres behind 3-1
/// and 10-1 and 0.75 real metres behind east 64-3. Between east 62-4 and 63-3 lies a slot 1.1 real
/// metres wide and up to 5.8 real metres deep.
#[rustfmt::skip]
const HELD_BACK: [Shares<'static>; 26] = [
    ("1-1", &[0.25, 0.5], &[0.25, 0.5]),
    ("3-1", &[0.25, 0.5, 0.75], &[0.25, 0.5, 0.75]),
    ("4-0", &[], &[0.5]),
    ("5-0", &[], &[0.75]),
    ("6-1", &[], &[0.75]),
    ("8-1", &[], &[0.5]),
    ("10-1", &[0.25, 0.5, 0.75], &[0.25, 0.5, 0.75]),
    ("24-1", &[], &[0.25]),
    ("26-1", &[0.25, 0.5], &[0.25, 0.5]),
    ("31-0", &[0.25], &[0.5]),
    ("35-1", &[0.25], &[0.25]),
    ("37-1", &[], &[0.25]),
    ("39-1", &[0.5], &[0.5, 0.75]),
    ("41-0", &[], &[0.5, 0.75]),
    ("42-0", &[], &[0.5]),
    ("43-0", &[], &[0.25]),
    ("44-1", &[], &[0.25]),
    ("46-1", &[0.25], &[0.25]),
    ("east 62-0", &[0.25], &[0.75]),
    ("east 62-4", &[0.25, 0.5, 0.75], &[0.25, 0.5, 0.75]),
    ("east 63-0", &[0.75], &[0.5, 0.75]),
    ("east 63-3", &[0.25, 0.5, 0.75], &[0.25, 0.5, 0.75]),
    ("east 63-6", &[], &[0.5]),
    ("east 64-0", &[0.25], &[0.5, 0.75]),
    ("east 64-3", &[0.25, 0.5, 0.75], &[0.25, 0.5, 0.75]),
    ("east 64-9", &[], &[0.25]),
];

/// Where the surveyor catches the hand rail and keeps hanging from it. In an earlier run of this test
/// they hung there at a run too. Why is not known.
const HANGS: [Shares<'static>; 1] = [("31-0", &[0.25], &[])];

impl Rail {
    /// A place `share` of the way up, `beside` city units from the railing, over the steps.
    pub(super) fn place(&self, share: f32, beside: f32) -> Vec3 {
        self.low.lerp(self.high, share) + self.steps.extend(0.).xzy() * beside + Vec3::Y * ROOT
    }

    /// The share of the railing the walk leaves out at each end: none of a stretch too short for it,
    /// whose railing goes on straight.
    fn end_of_the_walk(&self) -> f32 {
        let share = FROM_THE_END / (self.high - self.low).xz().length();
        if share < 0.5 { share } else { 0. }
    }

    fn along(&self) -> Vec2 {
        (self.high - self.low).xz().normalize()
    }
}

/// The surveyor in the installed city.
pub(super) struct OnTheStairs {
    pub(super) surveyor: Walker,
    pub(super) rules: WalkRules,
    stone: Stone,
}

impl OnTheStairs {
    pub(super) fn open() -> Self {
        let (app, _file) = loaded(Source::Tidewarden);
        let surveyor = app.world().resource::<OnFoot>().walker;
        assert!(surveyor.has_climb && surveyor.balance.ready);
        Self::with(surveyor)
    }

    /// The same surveyor in a city of their own.
    pub(super) fn with(surveyor: Walker) -> Self {
        Self {
            surveyor,
            rules: WalkRules::trial(),
            stone: Stone::City(installed_ground()),
        }
    }

    /// The stone with every cell near `feet` read, as the game has it before anybody walks there.
    pub(super) fn stone_at(&mut self, feet: Vec3) -> &Stone {
        let Stone::City(ground) = &mut self.stone else {
            unreachable!("the city's own ground")
        };
        hold(ground, feet);
        &self.stone
    }

    /// The surveyor on the ground at `place`, facing `heading`.
    pub(super) fn standing_at(&mut self, place: Vec3, heading: Vec2) -> Walker {
        let rules = self.rules;
        Walker {
            feet: feet_under(self.stone_at(place), place, &rules),
            facing: yaw_of(heading),
            ..self.surveyor
        }
    }

    /// One frame of `dt` seconds with these keys, the camera looking along `yaw`.
    pub(super) fn step(&mut self, walker: &mut Walker, keys: Steering, yaw: f32, dt: f32) {
        let rules = self.rules;
        let stone = self.stone_at(walker.feet);
        walker.follow_keys(keys, yaw, stone, &rules);
        let way = walker.pace(keys, yaw, ANY_VELOCITY, &rules, dt);
        walker.step(stone, way, &rules, dt);
        walker.settle(dt);
    }

    /// W until the walker is past `end`, for at most twice the time that takes. Where they are then.
    fn walk_past(&mut self, mut walker: Walker, end: Vec3, rate: u16) -> Vec3 {
        let (way, yaw) = ((end - walker.feet).xz(), walker.facing);
        let heading = way.normalize();
        let ahead = Steering {
            forward: 1.,
            ..default()
        };
        let dt = 1. / f32::from(rate);
        let seconds = 2. * way.length() / self.rules.scale.metres(self.rules.walk_m_s);
        for _ in 0..(seconds / dt) as u32 {
            self.step(&mut walker, ahead, yaw, dt);
            if (walker.feet - end).xz().dot(heading) >= 0. {
                break;
            }
        }
        walker.feet
    }
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn the_surveyor_walks_up_and_down_beside_the_side_railings() {
    let mut stairs = OnTheStairs::open();
    let mut stuck = Vec::new();
    for rail in &RAILS {
        let end = rail.end_of_the_walk();
        for rate in [20_u16, 60, 144] {
            for (way, from, to) in [("up", end, 1. - end), ("down", 1. - end, end)] {
                let heading = rail.along() * (to - from).signum();
                let start = stairs.standing_at(rail.place(from, BESIDE), heading);
                let end = rail.place(to, BESIDE);
                let off = stairs.walk_past(start, end, rate) - end;
                let aside = off.xz().dot(rail.steps).abs();
                if off.xz().dot(heading) < 0. || off.y.abs() > 0.9 || aside > 0.3 {
                    let name = rail.name;
                    stuck.push(format!(
                        "{name} {way} at {rate} Hz: ends {off} from its end"
                    ));
                }
            }
        }
    }
    assert!(stuck.is_empty(), "{stuck:#?}");
}

/// How one try to get over the railing went.
struct Crossing {
    /// The highest the feet came over their start, in real metres.
    rose_m: f32,
    /// From the railing to the feet at the end, in real metres. Above zero is behind it.
    behind_m: f32,
    /// The end over the start, in real metres.
    ends_m: f32,
    posture: Posture,
}

impl std::fmt::Display for Crossing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:.2} m behind, rose {:.2} m, ends {:+.2} m, {:?}",
            self.behind_m, self.rose_m, self.ends_m, self.posture
        )
    }
}

/// How far up a railing the surveyor does not get over it, and where they still hang from it.
#[derive(Default)]
struct Tries {
    held: Vec<f32>,
    hanging: Vec<f32>,
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn space_takes_the_surveyor_over_the_side_railings_but_where_named() {
    let mut stairs = OnTheStairs::open();
    let (mut held, mut hanging) = (Vec::new(), Vec::new());
    for rail in &RAILS {
        let standing = tries_over(&mut stairs, rail, Keys::Space, BESIDE);
        let running = tries_over(&mut stairs, rail, Keys::SpaceAtARun, RUN_UP);
        held.push((rail.name, standing.held, running.held));
        hanging.push((rail.name, standing.hanging, running.hanging));
    }
    assert_eq!(where_any(&held), HELD_BACK);
    assert_eq!(where_any(&hanging), HANGS);
}

/// The railings of `found` where it happened at all.
fn where_any<'a>(found: &'a [(&'static str, Vec<f32>, Vec<f32>)]) -> Vec<Shares<'a>> {
    found
        .iter()
        .filter(|(_, standing, running)| !(standing.is_empty() && running.is_empty()))
        .map(|(name, standing, running)| (*name, &standing[..], &running[..]))
        .collect()
}

/// These keys from `beside` city units before the railing, at three places along it.
fn tries_over(stairs: &mut OnTheStairs, rail: &Rail, keys: Keys, beside: f32) -> Tries {
    let mut tries = Tries::default();
    for share in [0.25, 0.5, 0.75] {
        take_refusals();
        let start = stairs.standing_at(rail.place(share, beside), -rail.steps);
        let crossing = cross(stairs, start, keys, rail);
        println!("OVER {} {share} {keys:?}: {crossing}", rail.name);
        match crossing.posture {
            Posture::Standing => {}
            Posture::Climbing(_) => tries.hanging.push(share),
            other => panic!("{} {share} {keys:?} ends {other:?}", rail.name),
        }
        if crossing.behind_m < 0. {
            println!("     refused: {:?}", counted(take_refusals()));
            tries.held.push(share);
        }
    }
    tries
}

/// These keys, then W while the hands hold, until the walker stands or lies again, for at most 9 s.
fn cross(stairs: &mut OnTheStairs, start: Walker, keys: Keys, rail: &Rail) -> Crossing {
    let (mut walker, yaw) = (start, start.facing);
    let (mut rose, mut left) = (0_f32, false);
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
        stairs.step(&mut walker, steering, yaw, FRAME_S);
        rose = rose.max(walker.feet.y - start.feet.y);
        let busy = matches!(
            walker.posture,
            Posture::InTheAir(_) | Posture::Climbing(_) | Posture::Rolling(_)
        );
        left |= busy;
        if left && !busy || !left && frame > 90 {
            break;
        }
    }
    let from_rail = (walker.feet - rail.place(0., 0.)).xz().dot(rail.steps);
    let scale = &stairs.rules.scale;
    Crossing {
        rose_m: scale.real(rose),
        behind_m: scale.real(-from_rail),
        ends_m: scale.real(walker.feet.y - start.feet.y),
        posture: walker.posture,
    }
}
