//! The railing beside the side flights and the east flight. Its hand rail is one real metre over
//! the steps. The surveyor walks beside it, goes over it with Space and lands behind it.
use super::*;
use crate::home::on_foot::walker::yaw_of;

/// One sloping stretch of the railing, along the top of its kerb, in city units over the root.
struct Rail {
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
const RAILS: [Rail; 32] = [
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
    rail("east 63-3", [96.25, 13.71, 77.95], [96.25, 19.78, 95.95], Vec2::X),
    rail("east 63-6", [118., 8.98, 70.25], [104.03, 13.7, 70.25], Vec2::Y),
    rail("east 64-0", [82.75, 26.99, 81.75], [54., 36.72, 81.75], Vec2::NEG_Y),
    rail("east 64-3", [85.25, 20.48, 97.05], [85.25, 26.91, 77.75], Vec2::X),
    rail("east 64-9", [103.75, 13.72, 78.1], [103.75, 19.78, 95.95], Vec2::NEG_X),
    rail("east 65-0", [118., 8.98, 77.75], [104.1, 13.68, 77.75], Vec2::NEG_Y),
];

/// From the middle of the railing to the middle of who walks beside it. The body and half a post
/// are 1.12 wide together.
const BESIDE: f32 = 1.25;

/// How far from the ends of a railing the walk begins and stops. There it turns across the way or
/// meets a wall.
const FROM_THE_END: f32 = 1.3;

/// The railings nobody gets over from the steps. A wall stands 0.1 real metres behind 3-1 and 10-1
/// and 0.75 behind east 64-3. Between east 62-4 and 63-3 lies a slot 1.1 wide and up to 5.8 deep.
const HELD_BACK: [&str; 5] = ["3-1", "10-1", "east 62-4", "east 63-3", "east 64-3"];

impl Rail {
    /// A place `share` of the way up, `beside` city units from the railing, over the steps.
    fn place(&self, share: f32, beside: f32) -> Vec3 {
        self.low.lerp(self.high, share) + self.steps.extend(0.).xzy() * beside + Vec3::Y * ROOT
    }

    fn along(&self) -> Vec2 {
        (self.high - self.low).xz().normalize()
    }
}

fn installed_ground() -> Ground {
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    block_on(Ground::open(cells, CityPins::installed(), ROOT)).unwrap()
}

/// The stone with every cell near `feet` read, as the game has it before anybody walks there.
fn with_the_stone_at(stone: &mut Stone, feet: Vec3) -> &Stone {
    let Stone::City(ground) = stone else {
        unreachable!("the city's own ground")
    };
    hold(ground, feet);
    stone
}

#[test]
#[ignore = "opens the installed walking cells"]
fn the_surveyor_walks_up_and_down_beside_every_side_railing() {
    let (_app, _file) = loaded(Source::Tidewarden);
    let rules = WalkRules::trial();
    let mut stone = Stone::City(installed_ground());
    let mut stuck = Vec::new();
    for rail in &RAILS {
        for rate in [20_u16, 60, 144] {
            let end = FROM_THE_END / (rail.high - rail.low).xz().length();
            for (way, from, to) in [("up", end, 1. - end), ("down", 1. - end, end)] {
                let (start, end) = (rail.place(from, BESIDE), rail.place(to, BESIDE));
                let heading = rail.along() * (to - from).signum();
                let last = walk_past(&mut stone, start, end, heading, rate, &rules);
                let off = last - end;
                let aside = off.xz().dot(rail.steps).abs();
                if off.xz().dot(heading) < 0. || off.y.abs() > 0.9 || aside > 0.3 {
                    stuck.push(format!(
                        "{} {way} at {rate} Hz: ends {off} from its end",
                        rail.name
                    ));
                }
            }
        }
    }
    assert!(stuck.is_empty(), "{stuck:#?}");
}

/// W from `start` until the walker is past `end`, for at most twice the time that takes.
fn walk_past(
    stone: &mut Stone,
    start: Vec3,
    end: Vec3,
    heading: Vec2,
    rate: u16,
    rules: &WalkRules,
) -> Vec3 {
    let yaw = yaw_of(heading);
    let mut walker = Walker {
        feet: feet_under(with_the_stone_at(stone, start), start, rules),
        facing: yaw,
        ..default()
    };
    let keys = Steering {
        forward: 1.,
        ..default()
    };
    let dt = 1. / f32::from(rate);
    let seconds = 2. * (end - start).xz().length() / rules.scale.metres(rules.walk_m_s);
    for _ in 0..(seconds / dt) as u32 {
        let stone = with_the_stone_at(stone, walker.feet);
        walker.follow_keys(keys, yaw, stone, rules);
        let way = walker.pace(keys, yaw, ANY_VELOCITY, rules, dt);
        walker.step(stone, way, rules, dt);
        if (walker.feet - end).xz().dot(heading) >= 0. {
            break;
        }
    }
    walker.feet
}

/// How one try to get over the railing went.
struct Crossing {
    /// The highest the feet came over their start, in real metres.
    rose_m: f32,
    /// From the railing to the feet at the end, in real metres. Above zero is behind it.
    behind_m: f32,
    /// The end over the start, in real metres.
    ends_m: f32,
    posture: &'static str,
    hung: bool,
}

impl std::fmt::Display for Crossing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hung = if self.hung { ", hung by the hands" } else { "" };
        write!(
            f,
            "{:.2} m behind, rose {:.2} m, ends {:+.2} m, {}{hung}",
            self.behind_m, self.rose_m, self.ends_m, self.posture
        )
    }
}

#[test]
#[ignore = "opens the installed walking cells and the surveyor"]
fn space_takes_the_surveyor_over_the_side_railings_with_room_behind() {
    let (app, _file) = loaded(Source::Tidewarden);
    let surveyor = app.world().resource::<OnFoot>().walker;
    assert!(surveyor.has_climb && surveyor.balance.ready);
    let rules = WalkRules::trial();
    let mut stone = Stone::City(installed_ground());
    let mut held = Vec::new();
    for rail in &RAILS {
        let mut crossed = false;
        for share in [0.25, 0.5, 0.75] {
            for (keys, beside) in [(Keys::Space, BESIDE), (Keys::SpaceAtARun, 3.5)] {
                let place = rail.place(share, beside);
                let start = Walker {
                    feet: feet_under(with_the_stone_at(&mut stone, place), place, &rules),
                    facing: yaw_of(-rail.steps),
                    ..surveyor
                };
                take_refusals();
                let crossing = cross(start, keys, rail, &mut stone, &rules);
                let notes = take_refusals();
                println!("OVER {} {share} {keys:?}: {crossing}", rail.name);
                if crossing.behind_m < 0. {
                    println!("     refused: {:?}", counted(notes));
                } else {
                    assert_eq!(crossing.posture, "stands", "behind {}", rail.name);
                    crossed = true;
                }
            }
        }
        if !crossed {
            held.push(rail.name);
        }
    }
    held.retain(|name| !HELD_BACK.contains(name));
    assert!(held.is_empty(), "no way over {held:?}");
}

/// Space, and W while the hands hold, until the walker stands or lies again, for at most 9 s.
fn cross(
    mut walker: Walker,
    keys: Keys,
    rail: &Rail,
    stone: &mut Stone,
    rules: &WalkRules,
) -> Crossing {
    let (start, yaw) = (walker.feet, walker.facing);
    let (mut rose, mut hung, mut left) = (0_f32, false, false);
    for frame in 0..540 {
        let hangs = matches!(walker.posture, Posture::Climbing(climb) if climb.hanging());
        hung |= hangs;
        let steering = match (left, hangs) {
            (false, _) => keys.at(frame),
            (true, hangs) => Steering {
                forward: f32::from(hangs),
                ..default()
            },
        };
        let stone = with_the_stone_at(stone, walker.feet);
        walker.follow_keys(steering, yaw, stone, rules);
        let way = walker.pace(steering, yaw, ANY_VELOCITY, rules, FRAME_S);
        walker.step(stone, way, rules, FRAME_S);
        walker.settle(FRAME_S);
        rose = rose.max(walker.feet.y - start.y);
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
    Crossing {
        rose_m: rules.scale.real(rose),
        behind_m: rules.scale.real(-from_rail),
        ends_m: rules.scale.real(walker.feet.y - start.y),
        posture: match walker.posture {
            Posture::Standing => "stands",
            Posture::Crouched => "crouches",
            Posture::Rolling(_) => "rolls",
            Posture::Lying(_) => "lies",
            Posture::InTheAir(_) => "in the air",
            Posture::Climbing(_) => "climbs",
        },
        hung,
    }
}
