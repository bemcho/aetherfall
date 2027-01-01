//! The body among people. Most tests ask the walker over made-up stone, one picture after the
//! other, with everybody where the picture before drew them.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use super::{
    super::{
        people::{AmongPeople, Post},
        stone::Footing,
        walker::ANY_VELOCITY,
    },
    *,
};
use crate::home::{
    city_scale::CityScale,
    walkers::{
        figures::{
            Kind, ResidentRules,
            walk_reach::{Skeleton, SkinPoint},
        },
        life::{Gait, LifeState, Role, Walker as Resident, WalkerId, crew_member, crew_state},
    },
};

const RATES: [u16; 3] = [20, 60, 144];
/// The player's body and somebody's, side by side.
const APART_M: f32 = 0.65;
/// A millimetre.
const NEARLY: f32 = 0.001;
/// `TOUCH_M` of `gt_collision`, which keeps it to itself: what a body presses into a wall by less than
/// this only touches it. In the units that the stone is given, here metres.
const STONES_TOUCH: f32 = 0.002;
const NORTH: Steering = Steering {
    forward: 1.,
    holds_w: false,
    right: 0.,
    runs: false,
    crouches: false,
    crawls: false,
    jumps: false,
    rolls: None,
    roll_keys: [KeyState {
        held: false,
        released: false,
    }; 4],
};
const RUN_NORTH: Steering = Steering {
    runs: true,
    ..NORTH
};
const NO_KEY: Steering = Steering {
    forward: 0.,
    ..NORTH
};

#[derive(Clone)]
struct Somebody {
    who: Resident,
    gait: Gait,
    stands: Transform,
}

impl Somebody {
    /// A grown person who looks north, 0.35 m wide to a side.
    fn at(x: f32, z: f32) -> Self {
        let residents = ResidentRules::as_written();
        Self {
            who: Resident {
                height_m: 1.8,
                reach_m: 0.35,
                size: 1.,
                ..crew_member(WalkerId(0), &residents)
            },
            gait: Gait::Follows,
            stands: Transform::from_xyz(x, 0., z),
        }
    }

    fn child(x: f32, z: f32) -> Self {
        let mut child = Self::at(x, z);
        child.who.role = Role::Child;
        child.who.height_m = 1.15;
        child.who.reach_m = 0.21;
        child
    }

    fn dog(x: f32, z: f32) -> Self {
        let mut dog = Self::at(x, z);
        dog.who.role = Role::Dog;
        dog.who.height_m = 0.68;
        dog.who.reach_m = 0.28;
        dog
    }

    fn sits(self) -> Self {
        Self {
            gait: Gait::Sits { done: 0.5 },
            ..self
        }
    }

    fn turned(mut self, yaw: f32) -> Self {
        self.stands.rotation = Quat::from_rotation_y(yaw);
        self
    }

    fn on_ground_at(mut self, y: f32) -> Self {
        self.stands.translation.y = y;
        self
    }

    fn posts(&self) -> Vec<Post> {
        let state = LifeState {
            gait: self.gait,
            ..crew_state(false, 0., 1., 1.)
        };
        Post::row_of(&self.who, &state, &self.stands)
    }

    fn away_from(&self, feet: Vec3) -> f32 {
        self.stands.translation.xz().distance(feet.xz())
    }
}

fn posts_of(people: &[Somebody]) -> Vec<Post> {
    people.iter().flat_map(Somebody::posts).collect()
}

type Face = [Vec3; 3];

fn quad([a, b, c, d]: [Vec3; 4]) -> [Face; 2] {
    [[a, b, c], [a, c, d]]
}

/// Level ground at `y` between two corners on (x, z).
fn floor(y: f32, west_north: Vec2, east_south: Vec2) -> [Face; 2] {
    let ([west, north], [east, south]) = (west_north.to_array(), east_south.to_array());
    quad([
        Vec3::new(west, y, south),
        Vec3::new(east, y, south),
        Vec3::new(east, y, north),
        Vec3::new(west, y, north),
    ])
}

/// An upright wall between two places on (x, z).
fn wall(from: Vec2, to: Vec2, low: f32, high: f32) -> [Face; 2] {
    let at = |place: Vec2, y| Vec3::new(place.x, y, place.y);
    quad([at(from, low), at(to, low), at(to, high), at(from, high)])
}

fn stone(faces: impl IntoIterator<Item = [Face; 2]>) -> SolidMesh {
    let faces: Vec<Face> = faces.into_iter().flatten().collect();
    SolidMesh::new(&faces).unwrap()
}

fn open_ground() -> [Face; 2] {
    floor(0., Vec2::splat(-12.), Vec2::splat(12.))
}

/// The walk with `keys` held for `seconds`, and where the feet were after each picture. `people`
/// says where everybody stands after so many seconds.
fn walk(
    walker: &mut Walker,
    solid: &SolidMesh,
    people: impl Fn(f32) -> Vec<Somebody>,
    keys: Steering,
    rate: u16,
    seconds: f32,
) -> Vec<Vec3> {
    let (rules, picture) = (WalkRules::in_metres(), 1. / f32::from(rate));
    let mut way = vec![walker.feet];
    for count in 0..(seconds * f32::from(rate)).round() as u16 {
        let steering = Steering {
            rolls: keys.rolls.filter(|_| count == 0),
            jumps: keys.jumps && count == 0,
            ..keys
        };
        let everybody = posts_of(&people(f32::from(count) * picture));
        let among = AmongPeople::of(everybody, rules.body().radius_m, solid);
        walker.follow_keys(steering, 0., &among, &rules);
        let along = walker.pace(steering, 0., ANY_VELOCITY, &rules, picture);
        walker.step(&among, along, &rules, picture);
        way.push(walker.feet);
    }
    way
}

fn walker_at(x: f32, z: f32) -> Walker {
    Walker {
        feet: Vec3::new(x, 0., z),
        ..default()
    }
}

#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
#[test]
fn grip_waits_when_somebody_steps_onto_the_landing() {
    let rules = WalkRules::in_metres();
    let on = climb::stone(&climb::obstacle(2.28, 3., 0.));
    let mut w = climb::ready();
    w.balance.ready = true;
    w.feet.z = -0.44;
    climb::space(&mut w, &on);
    for _ in 0..60 {
        climb::advance(&mut w, &on, 1. / 60.);
    }
    let hanging = |w: Walker| matches!(w.posture, Posture::Climbing(c) if c.hanging());
    assert!(hanging(w));
    assert!(!w.is_on_a_checked_way(), "the stone is read on");
    let adult = Somebody::at(0.1, -1.67).on_ground_at(2.28);
    let crowd = AmongPeople::of(adult.posts(), rules.body().radius_m, &on);
    let feet = w.feet;
    w.follow_keys(NORTH, 0., &crowd, &rules);
    assert!(
        hanging(w) && w.feet == feet,
        "pulled through the new arrival"
    );
    w.follow_keys(NORTH, 0., &on, &rules);
    assert!(!hanging(w));
    assert!(w.is_on_a_checked_way(), "the stone stays as it is");
    for _ in 0..180 {
        climb::advance(&mut w, &on, 1. / 60.);
        if w.posture == Posture::Standing {
            break;
        }
    }
    assert!(w.posture == Posture::Standing && (w.feet.y - 2.28).abs() < 0.01);
}

#[test]
fn a_person_on_the_far_side_prevents_a_climb_even_after_takeoff() {
    let on = climb::rail();
    let rules = WalkRules::in_metres();
    let adult = Somebody::at(0.1, -1.75);
    let among = AmongPeople::of(adult.posts(), rules.body().radius_m, &on);
    let mut walker = climb::ready();
    climb::space(&mut walker, &among);
    assert!(matches!(walker.posture, Posture::InTheAir(_)));
    let mut walker = climb::ready();
    climb::space(&mut walker, &on);
    climb::advance(&mut walker, &on, 0.2);
    assert!(matches!(walker.posture, Posture::Climbing(_)));
    climb::advance(&mut walker, &among, 0.2);
    assert_eq!(walker.posture, Posture::Standing);
    assert_eq!(walker.feet, Vec3::ZERO);
    assert_eq!(walker.velocity_m_s, Vec2::ZERO);
}

/// The same behind a low wall that only the hands take.
#[cfg(all(feature = "walk-ragdoll", not(target_arch = "wasm32")))]
#[test]
fn a_person_behind_a_low_wall_leaves_a_jump_and_no_hang() {
    let on = climb::stone(&climb::obstacle(1., 0.3, 0.));
    let rules = WalkRules::in_metres();
    let adult = Somebody::at(0.1, -1.75);
    let among = AmongPeople::of(adult.posts(), rules.body().radius_m, &on);
    for rate in RATES {
        let mut w = climb::ready();
        w.balance.ready = true;
        w.feet.z = -0.44;
        climb::space(&mut w, &among);
        assert!(matches!(w.posture, Posture::InTheAir(_)), "{w:?}");
        for _ in 0..rate {
            climb::advance(&mut w, &among, 1. / f32::from(rate));
            assert!(!matches!(w.posture, Posture::Climbing(_)), "{w:?}");
        }
        assert!(w.posture == Posture::Standing && w.feet.z > -0.79, "{w:?}");
    }
}

/// Start on clear stone, then let somebody enter the old or the remaining
/// corridor at a particular point in the measured one-metre climb.
fn partway(on: &Stone, rate: u16, seconds: f32) -> Walker {
    let mut walker = climb::ready();
    climb::space(&mut walker, on);
    for _ in 0..(seconds * f32::from(rate)).ceil() as u16 {
        climb::advance(&mut walker, on, 1. / f32::from(rate));
    }
    assert!(matches!(walker.posture, Posture::Climbing(_)), "{walker:?}");
    walker
}

#[test]
fn rails_repair_somebody_behind_cannot_recall_the_walker() {
    let on = climb::rail();
    for rate in RATES {
        for seconds in [0.51, 0.95] {
            for behind in [0., 0.30] {
                let mut walker = partway(&on, rate, seconds);
                let adult = Somebody::at(0., behind);
                let among = AmongPeople::of(adult.posts(), 0.30, &on);
                let last = walker.feet;
                for _ in 0..rate * 2 {
                    climb::advance(&mut walker, &among, 1. / f32::from(rate));
                    assert!(
                        walker.feet.z <= last.z + NEARLY,
                        "{rate} Hz, {seconds}: {walker:?}"
                    );
                    assert!(adult.away_from(walker.feet) >= APART_M - NEARLY);
                    if walker.posture == Posture::Standing {
                        break;
                    }
                }
                assert_eq!(walker.posture, Posture::Standing);
                assert!(walker.feet.z < -1.60 && walker.feet.y.abs() < NEARLY);
            }
        }
    }
}

#[test]
fn rails_repair_a_bystander_entering_the_four_metre_query_during_a_drop() {
    use bevy::ecs::system::SystemState;
    let on = climb::stone(&climb::obstacle(1., 0.07, 2.9));
    let mut world = World::new();
    let person = Somebody::at(0., -2.98).on_ground_at(-2.9);
    world.spawn((
        person.who,
        crew_state(false, 0., 1., 1.),
        person.stands,
        Visibility::Visible,
    ));
    let mut query = SystemState::<People>::new(&mut world);
    let people = query.get(&world).unwrap();
    let rules = WalkRules::in_metres();
    for rate in RATES {
        let mut walker = climb::ready();
        let near = |feet| AmongPeople::near(feet, &people, &on, &rules);
        let initial = near(walker.feet);
        climb::space(&mut walker, &initial);
        assert!(matches!(walker.posture, Posture::Climbing(_)));
        for _ in 0..rate * 3 {
            let among = near(walker.feet);
            climb::advance(&mut walker, &among, 1. / f32::from(rate));
            if walker.posture == Posture::Standing {
                break;
            }
        }
        assert_eq!(walker.posture, Posture::Standing);
        assert!(
            (walker.feet.y + 2.9).abs() < 0.01 && walker.feet.z < -1.6,
            "{rate} Hz: {walker:?}"
        );
    }
}

#[test]
fn rails_repair_a_known_occupied_landing_beyond_four_metres_refuses_at_launch() {
    use bevy::ecs::system::RunSystemOnce;
    let home = Scratch::new("climb-known-landing");
    let (mut app, _) = trial(&home);
    begin(&mut app);
    app.insert_resource(climb::stone(&climb::obstacle(1., 0.07, 2.9)));
    let from = Vec3::Z * 0.75;
    let adult = Somebody::at(0., -2.18).on_ground_at(-2.9);
    assert!(adult.stands.translation.distance(from) > 4.);
    assert!(adult.away_from(Vec3::NEG_Z * 1.676_378) < APART_M);
    let world = app.world_mut();
    world.spawn((
        adult.who,
        crew_state(false, 0., 1., 1.),
        adult.stands,
        Visibility::Visible,
    ));
    {
        let mut walk = world.resource_mut::<OnFoot>();
        walk.rules = WalkRules::in_metres();
        walk.walker = Walker {
            feet: from,
            velocity_m_s: Vec2::NEG_Y * 4.5,
            ..climb::ready()
        };
        walk.active = true;
        walk.steering = Steering {
            jumps: true,
            ..RUN_NORTH
        };
    }
    world.run_system_once(super::super::step).unwrap();
    assert!(
        matches!(posture(&app), Posture::InTheAir(_)),
        "{:?}",
        posture(&app)
    );
}

#[test]
fn rails_repair_if_both_ends_fill_wait_for_either_to_clear() {
    let on = climb::rail();
    let origin = Somebody::at(0., 0.22);
    let exit = Somebody::at(0., -1.76);
    let both = AmongPeople::of(posts_of(&[origin.clone(), exit.clone()]), 0.30, &on);
    for rate in RATES {
        for clear_exit in [true, false] {
            let dt = 1. / f32::from(rate);
            let mut walker = partway(&on, rate, 0.21);
            let held = walker.feet;
            assert!(origin.away_from(held) > APART_M);
            for _ in 0..rate / 2 {
                climb::advance(&mut walker, &both, dt);
                assert_eq!(walker.feet, held, "the way back is occupied");
                assert!(matches!(walker.posture, Posture::Climbing(_)));
            }
            let stays = if clear_exit { &origin } else { &exit };
            let among = AmongPeople::of(stays.posts(), 0.30, &on);
            for _ in 0..rate * 2 {
                climb::advance(&mut walker, &among, dt);
                assert!(stays.away_from(walker.feet) >= APART_M - NEARLY);
                if walker.posture == Posture::Standing {
                    break;
                }
            }
            assert_eq!(walker.posture, Posture::Standing);
            if clear_exit {
                assert!(walker.feet.z < -1.6);
            } else {
                assert_eq!(walker.feet, Vec3::ZERO);
            }
        }
    }
}

#[test]
fn rails_final_a_late_bystander_cannot_hold_the_climber_in_the_air_forever() {
    let on = climb::rail();
    let origin = Somebody::at(0., 0.22);
    let exit = Somebody::at(0.10, -1.676_378);
    let among = AmongPeople::of(posts_of(&[origin, exit.clone()]), 0.30, &on);
    let rules = WalkRules::in_metres();
    for rate in RATES {
        let dt = 1. / f32::from(rate);
        for elapsed in [0.21, 0.55] {
            let mut walker = partway(&on, rate, elapsed);
            let waiting = walker.feet;
            for frame in 0..3 * rate {
                let before = walker.feet;
                climb::advance(&mut walker, &among, dt);
                if frame < rate / 2 {
                    assert_eq!(walker.feet, waiting);
                }
                assert!(walker.feet.xz().distance(before.xz()) <= 4. * dt);
                if walker.posture == Posture::Standing {
                    break;
                }
            }
            assert_eq!(walker.posture, Posture::Standing, "{elapsed}s at {rate} Hz");
            assert!(walker.feet.z < -1.6 && walker.feet.y.abs() < 0.0001);
            let away = keys_for(Vec2::NEG_X);
            let before = exit.away_from(walker.feet);
            walker.follow_keys(away, 0., &among, &rules);
            let way = walker.pace(away, 0., ANY_VELOCITY, &rules, dt);
            walker.step(&among, way, &rules, dt);
            assert!(exit.away_from(walker.feet) > before);
        }
    }
}

/// As for the ordinary jump, a person arriving directly underneath cannot
/// suspend a fall. The player can leave that contact on the very next step.
#[test]
fn rails_repair_a_late_arrival_below_the_fall_allows_immediate_walk_out() {
    let on = climb::rail();
    let at = Somebody::at(0.10, -1.676_378);
    let both = AmongPeople::of(posts_of(&[Somebody::at(0., 0.), at.clone()]), 0.30, &on);
    let rules = WalkRules::in_metres();
    for rate in RATES {
        let dt = 1. / f32::from(rate);
        let mut walker = partway(&on, rate, 0.96);
        let mut last = walker.feet;
        for _ in 0..rate {
            climb::advance(&mut walker, &both, dt);
            assert!(
                walker.feet.z < -1.6 && walker.feet.y <= last.y + NEARLY,
                "{rate}: {walker:?}"
            );
            last = walker.feet;
            if walker.feet.y.abs() < 0.0001 {
                break;
            }
        }
        assert!(walker.feet.y.abs() < 0.0001);
        let away = keys_for(Vec2::NEG_X);
        for _ in 0..rate {
            let before = at.away_from(walker.feet);
            walker.follow_keys(away, 0., &both, &rules);
            let way = walker.pace(away, 0., ANY_VELOCITY, &rules, dt);
            walker.step(&both, way, &rules, dt);
            assert!(at.away_from(walker.feet) > before, "{rate} Hz: {walker:?}");
        }
        assert!(walker.feet.x < -1.);
    }
}

/// The most that any picture led back against the held key.
fn led_back(way: &[Vec3], heading: Vec2) -> f32 {
    way.windows(2)
        .map(|pair| (pair[0] - pair[1]).xz().dot(heading))
        .fold(0., f32::max)
}

fn all_round() -> impl Iterator<Item = Vec2> {
    (0..12_u8).map(|part| Vec2::from_angle(TAU * f32::from(part) / 12.))
}

fn keys_for(heading: Vec2) -> Steering {
    Steering {
        forward: -heading.y,
        right: heading.x,
        ..NORTH
    }
}

/// How far the best of twelve held directions leads in a second at the walk's pace.
fn way_out_m(from: Vec3, solid: &SolidMesh, people: &[Somebody]) -> f32 {
    all_round()
        .map(|heading| {
            let mut walker = walker_at(from.x, from.z);
            walk(
                &mut walker,
                solid,
                |_| people.to_vec(),
                keys_for(heading),
                20,
                1.,
            );
            walker.feet.distance(from)
        })
        .fold(0., f32::max)
}

// 1. Into somebody.

/// Fails if people do not count, if the body is pushed out of them, or if it creeps at rest.
#[test]
fn a_run_straight_into_somebody_stops_at_them_and_stays_still() {
    let solid = stone([open_ground()]);
    for rate in RATES {
        let mut walker = walker_at(0., 0.);
        let one = || vec![Somebody::at(0., -3.)];
        let way = walk(&mut walker, &solid, |_| one(), RUN_NORTH, rate, 2.);
        assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{rate} pictures a second");
        let stop = Vec3::new(0., 0., -3. + APART_M);
        assert!(walker.feet.distance(stop) < NEARLY, "{}", walker.feet);
        assert!(walker.velocity_m_s.length() < 0.02, "the legs stand");
        let at_rest = &way[way.len() - usize::from(rate) / 2..];
        assert!(at_rest.iter().all(|feet| *feet == at_rest[0]), "{rate}");
    }
}

/// Fails if whoever is not hit to the hair in the middle is crept round, with the figure turned aside.
#[test]
fn a_run_nearly_straight_into_somebody_stops_too_and_the_figure_looks_at_them() {
    let solid = stone([open_ground()]);
    for rate in RATES {
        for beside in [0.01, -0.03, 0.05] {
            let mut walker = walker_at(beside, 0.);
            let one = |_| vec![Somebody::at(0., -3.)];
            let way = walk(&mut walker, &solid, one, RUN_NORTH, rate, 2.);
            let case = format!(
                "{beside} m beside, {rate} pictures a second: {}",
                walker.feet
            );
            assert!(walker.feet.z > -3. + APART_M - 0.01, "{case}");
            assert!((walker.feet.x - beside).abs() < NEARLY, "{case}");
            assert!(walker.facing.abs() < 0.01, "{case}, {}", walker.facing);
            let at_rest = &way[way.len() - usize::from(rate) / 2..];
            assert!(at_rest.iter().all(|feet| *feet == at_rest[0]), "{case}");
        }
    }
}

/// Fails if the body only stops, if it is turned back and forth, or if a picture leaps.
#[test]
fn a_run_past_somebodys_side_slides_round_them() {
    let solid = stone([open_ground()]);
    for rate in RATES {
        for beside in [0.1, 0.3, 0.5] {
            let mut walker = walker_at(beside, 0.);
            let one = Somebody::at(0., -3.);
            let way = walk(
                &mut walker,
                &solid,
                |_| vec![one.clone()],
                RUN_NORTH,
                rate,
                2.5,
            );
            let case = format!("{beside} m beside, {rate} pictures a second");
            assert!(walker.feet.z < -4., "{case}: {}", walker.feet);
            assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{case}");
            assert!(led_back(&way, Vec2::X) < 1e-4, "{case}: to one side only");
            let run_m = WalkRules::in_metres().run_m_s / f32::from(rate);
            for pair in way.windows(2) {
                assert!(pair[0].distance(pair[1]) < run_m + NEARLY, "{case}");
                assert!(one.away_from(pair[1]) > APART_M - NEARLY, "{case}");
            }
        }
    }
}

/// Fails if the body gives way to somebody who walks into it, or holds itself to them.
#[test]
fn somebody_who_walks_into_a_standing_player_moves_nobody_and_lets_go() {
    let solid = stone([open_ground()]);
    let comes = |seconds: f32| vec![Somebody::at(0.05, -1.5 + 1.4 * seconds)];
    let mut walker = walker_at(0., 0.);
    let way = walk(&mut walker, &solid, comes, NO_KEY, 20, 1.);
    assert!(way.iter().all(|feet| *feet == Vec3::ZERO));
    // They stand 0.1 m from the player's middle now.
    let stay = |_| comes(1.);
    let mut deeper = walker;
    walk(&mut deeper, &solid, stay, NORTH, 20, 0.05);
    let before = comes(1.)[0].away_from(Vec3::ZERO);
    assert!(comes(1.)[0].away_from(deeper.feet) >= before - NEARLY);
    walk(&mut walker, &solid, stay, keys_for(Vec2::Y), 20, 1.);
    assert!(walker.feet.z > 1.3, "{}", walker.feet);
}

/// Fails if somebody who comes the other way throws the body back.
#[test]
fn somebody_who_comes_the_other_way_never_leads_the_player_back() {
    let solid = stone([open_ground()]);
    for rate in RATES {
        for beside in [0., 0.05, 0.3] {
            let comes = |seconds: f32| vec![Somebody::at(beside, -4. + 1.4 * seconds)];
            let way = walk(&mut walker_at(0., 0.), &solid, comes, NORTH, rate, 4.);
            assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{beside} at {rate}");
            let end = way.last().unwrap();
            assert!(end.z < -3., "{beside} at {rate}: past them, {end}");
        }
    }
}

// 2. Never stuck.

/// Fails if two who hold the body from two sides leave it no way.
#[test]
fn between_two_people_there_is_a_way_out_within_a_second() {
    let solid = stone([open_ground()]);
    let two = [Somebody::at(-0.3, -2.), Somebody::at(0.3, -2.)];
    let mut walker = walker_at(0., 0.);
    let way = walk(&mut walker, &solid, |_| two.to_vec(), RUN_NORTH, 60, 2.);
    assert_eq!(led_back(&way, Vec2::NEG_Y), 0.);
    assert!(walker.feet.z > -2., "they stand too close to pass");
    assert!(way_out_m(walker.feet, &solid, &two) > 0.9);
    // Both have come to stand in the player.
    assert!(way_out_m(Vec3::new(0., 0., -2.), &solid, &two) > 0.9);
}

/// Fails without the rule that people who leave no way out do not count.
#[test]
fn inside_a_family_of_three_there_is_a_way_out_within_a_second() {
    let solid = stone([open_ground()]);
    for apart in [0.3, 0.55, 0.7] {
        let family: Vec<Somebody> = [0., 1., 2.]
            .map(|part| Vec2::from_angle(TAU * part / 3.) * apart)
            .map(|at| Somebody::at(at.x, at.y))
            .to_vec();
        let out_m = way_out_m(Vec3::ZERO, &solid, &family);
        assert!(out_m > 0.9, "{apart} m from the middle: {out_m}");
    }
}

/// Fails if whoever is shut in between people and walls stays there, or leaves through a wall.
#[test]
fn in_a_corner_behind_people_there_is_a_way_out_and_it_is_not_the_wall() {
    let corner = Vec2::splat(-0.35);
    let solid = stone([
        open_ground(),
        wall(corner, Vec2::new(-0.35, 8.), 0., 3.),
        wall(corner, Vec2::new(8., -0.35), 0., 3.),
    ]);
    let ahead = Somebody::at(0.45, 0.45);
    let two = [Somebody::at(0.6, 0.), Somebody::at(0., 0.6)];
    for people in [&[ahead][..], &two] {
        assert!(way_out_m(Vec3::ZERO, &solid, people) > 0.6);
        for heading in all_round() {
            let mut walker = walker_at(0., 0.);
            let keys = keys_for(heading);
            let way = walk(&mut walker, &solid, |_| people.to_vec(), keys, 20, 1.);
            for feet in way {
                assert!(feet.x > -0.055 && feet.z > -0.055, "{heading}: {feet}");
            }
        }
    }
}

/// The body in the middle of two people, 1 cm into each, with a dog lengthways before and behind it.
/// Whoever's place is in `walk_on` walks, the others stand. Gives where each way of 10 cm leads.
fn steps_between_two_people_and_two_dogs(walk_on: &[usize]) -> Vec<(Vec2, Vec3)> {
    use bevy::ecs::system::SystemState;
    let between = [
        Somebody::at(-0.64, 0.),
        Somebody::at(0.64, 0.),
        Somebody::dog(0., -0.57).turned(FRAC_PI_2),
        Somebody::dog(0., 0.57).turned(FRAC_PI_2),
    ];
    let mut world = World::new();
    for (place, somebody) in between.into_iter().enumerate() {
        let state = crew_state(walk_on.contains(&place), 0., 1., 1.4);
        world.spawn((somebody.who, state, somebody.stands, Visibility::Visible));
    }
    let mut query = SystemState::<People>::new(&mut world);
    let people = query.get(&world).unwrap();
    let (solid, rules) = (stone([open_ground()]), WalkRules::in_metres());
    all_round()
        .map(|heading| {
            // The people of one picture, as the walk asks for them.
            let among = AmongPeople::near(Vec3::ZERO, &people, &solid, &rules);
            let step = among.step(Vec3::ZERO, heading * 0.1, rules.body(), rules.limits());
            (heading, step.feet)
        })
        .collect()
}

/// Fails if people who walk on count as holding the body for good: then nobody stops it for that
/// picture, and it goes into them.
#[test]
fn whoever_walks_on_does_not_shut_the_body_in_and_it_waits_for_them() {
    const EVERYBODY: &[usize] = &[0, 1, 2, 3];
    const ONE_DOG: &[usize] = &[3];
    for walk_on in [EVERYBODY, ONE_DOG] {
        for (heading, feet) in steps_between_two_people_and_two_dogs(walk_on) {
            for east in [-0.64, 0.64] {
                let away_m = feet.xz().distance(Vec2::new(east, 0.));
                assert!(away_m > 0.64 - NEARLY, "{walk_on:?}, {heading}: {feet}");
            }
        }
    }
}

/// Fails if the body is held for good by people and dogs who all stand.
#[test]
fn whoever_stands_all_round_the_body_lets_it_through() {
    for (heading, feet) in steps_between_two_people_and_two_dogs(&[]) {
        assert!(
            feet.xz().distance(heading * 0.1) < NEARLY,
            "{heading}: {feet}"
        );
    }
}

// 3. The stone has the last word.

/// Fails if a way round somebody is taken without asking the stone.
#[test]
fn a_wall_behind_or_beside_somebody_holds_as_ever() {
    // In a passage just wider than the body.
    let along = |x| wall(Vec2::new(x, -8.), Vec2::new(x, 8.), 0., 3.);
    let solid = stone([open_ground(), along(-0.4), along(0.4)]);
    for x in [-0.3, -0.05, 0.3] {
        for rate in RATES {
            let one = Somebody::at(x, -2.);
            let mut walker = walker_at(0., 0.);
            let way = walk(
                &mut walker,
                &solid,
                |_| vec![one.clone()],
                RUN_NORTH,
                rate,
                2.,
            );
            assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{x} at {rate}");
            for feet in &way {
                assert!(feet.x.abs() < 0.1 + NEARLY, "{x} at {rate}: {feet}");
                assert!(one.away_from(*feet) > APART_M - NEARLY, "{x} at {rate}");
            }
        }
    }
}

/// Fails if somebody at an edge, or before a block, leads the body off the one or up the other.
#[test]
fn round_somebody_at_an_edge_and_a_block_the_feet_stay_on_their_ground() {
    // The ground ends at x = 0.5, over a drop of 4 m or before a block 1 m high.
    let [north_edge, south_edge] = [Vec2::new(0.5, -12.), Vec2::new(0.5, 12.)];
    let ground = floor(0., Vec2::splat(-12.), south_edge);
    let beside = |y| floor(y, north_edge, Vec2::splat(12.));
    let drop = stone([ground, beside(-4.)]);
    let block = stone([ground, beside(1.), wall(north_edge, south_edge, 0., 1.)]);
    for solid in [&drop, &block] {
        for x in [-0.3, -0.1, 0.2] {
            for rate in RATES {
                let one = |_| vec![Somebody::at(x, -2.)];
                let way = walk(&mut walker_at(0., 0.), solid, one, RUN_NORTH, rate, 2.);
                assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{x} at {rate}");
                for feet in way {
                    assert!(feet.y.abs() < 0.01, "{x} at {rate}: {feet}");
                }
            }
        }
    }
}

// 4. Rolling and crouching onto somebody, and standing over them.

/// Fails if a roll goes on against somebody, or leaves the body in them.
#[test]
fn a_roll_ends_at_somebody_and_the_walker_stands_up_there() {
    let solid = stone([open_ground()]);
    let roll = Steering {
        rolls: Some(RollDirection::Forward),
        ..NO_KEY
    };
    for rate in RATES {
        let one = |_| vec![Somebody::at(0., -1.5)];
        let mut walker = walker_at(0., 0.);
        let way = walk(&mut walker, &solid, one, roll, rate, 1.5);
        assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{rate}");
        assert_eq!(walker.posture, Posture::Standing, "{rate}");
        assert!((walker.feet.z + 1.5 - APART_M).abs() < NEARLY, "{rate}");
        assert_eq!(walker.velocity_m_s, Vec2::ZERO, "{rate}");
    }
}

/// Fails if a crouched body passes through people, or if they keep it down.
#[test]
fn a_crouch_stops_at_somebody_and_stands_up_beside_them() {
    let solid = stone([open_ground()]);
    let one = |_| vec![Somebody::at(0., -1.5)];
    let mut walker = walker_at(0., 0.);
    let crouch = Steering {
        crouches: true,
        ..NORTH
    };
    walk(&mut walker, &solid, one, crouch, 20, 2.);
    assert_eq!(walker.posture, Posture::Crouched);
    assert!((walker.feet.z + 1.5 - APART_M).abs() < NEARLY);
    walk(&mut walker, &solid, one, NO_KEY, 20, 0.1);
    assert_eq!(walker.posture, Posture::Standing);
}

const CRAWL_NORTH: Steering = Steering {
    crawls: true,
    ..NORTH
};
const LIE: Steering = Steering {
    forward: 0.,
    ..CRAWL_NORTH
};

/// Somebody who lies with the head to the north, their middle at the origin.
fn lying(solid: &SolidMesh) -> Walker {
    let mut walker = walker_at(0., 0.);
    walk(&mut walker, solid, |_| vec![], LIE, 20, 0.1);
    assert!(is_lying(&walker));
    walker
}

fn is_lying(walker: &Walker) -> bool {
    matches!(walker.posture, Posture::Lying(_))
}

/// Fails if only the middle of a lying body meets people: its head would go through them.
#[test]
fn a_crawl_stops_with_its_head_at_somebody() {
    let solid = stone([open_ground()]);
    let mut walker = lying(&solid);
    let one = |_| vec![Somebody::at(0., -3.)];
    let way = walk(&mut walker, &solid, one, CRAWL_NORTH, 20, 4.);
    assert!(led_back(&way, Vec2::NEG_Y) < 1e-5);
    let head = walker.feet.z - WalkRules::in_metres().lying_ahead_m;
    assert!((head + 3. - APART_M).abs() < 0.005, "{head}");
    assert!(is_lying(&walker));
}

/// Fails if the body lies down onto somebody, or never lies down once they have gone.
#[test]
fn nobody_lies_down_onto_somebody_who_stands_before_them() {
    let solid = stone([open_ground()]);
    let mut walker = walker_at(0., 0.);
    let one = |_| vec![Somebody::at(0., -1.2)];
    walk(&mut walker, &solid, one, LIE, 20, 0.2);
    assert_eq!(walker.posture, Posture::Crouched);
    walk(&mut walker, &solid, |_| vec![], LIE, 20, 0.1);
    assert!(is_lying(&walker));
}

/// Fails if the body turns into somebody and out again while it slides round them: at 60 pictures a
/// second its head once swung 45 times. It turns out of the way and, past them, back: once. In the
/// city's units, for the stone's allowances are the same in every scale and in metres they are felt.
#[test]
fn a_crawl_round_somebody_does_not_shake() {
    let solid = stone([open_ground()]);
    let rules = WalkRules::trial();
    let radius = rules.body().radius_m;
    for rate in RATES {
        let picture = 1. / f32::from(rate);
        for x in [-1.5, -0.9, -0.45, 0.3, 1.35] {
            let mut somebody = Somebody::at(x, -3.);
            somebody.who.reach_m = 1.05;
            somebody.who.height_m = 5.4;
            let among = AmongPeople::of(somebody.posts(), radius, &solid);
            let mut walker = walker_at(0., 6.);
            let mut turns = Vec::new();
            for _ in 0..5 * rate {
                let before = walker.facing;
                walker.follow_keys(CRAWL_NORTH, 0., &among, &rules);
                let way = walker.pace(CRAWL_NORTH, 0., ANY_VELOCITY, &rules, picture);
                walker.step(&among, way, &rules, picture);
                let turned = walker.facing - before;
                if turned.abs() > 1e-3 {
                    turns.push(turned);
                }
            }
            let turned_back = turns.windows(2).filter(|pair| pair[0] * pair[1] < 0.);
            assert!(turned_back.count() <= 1, "{x} at {rate}: {turns:?}");
            assert!(is_lying(&walker));
            assert!(walker.feet.z < -1.5, "{x} at {rate}: {}", walker.feet);
        }
    }
}

/// Fails if whoever stands on the legs of a lying body holds it.
#[test]
fn a_lying_body_gets_out_from_under_somebody() {
    let solid = stone([open_ground()]);
    let on_the_legs = |_| vec![Somebody::at(0.1, 0.5)];
    let mut walker = lying(&solid);
    let west = Steering {
        crawls: true,
        ..keys_for(Vec2::NEG_X)
    };
    walk(&mut walker, &solid, on_the_legs, west, 20, 1.);
    let covered = walker.feet.length();
    assert!(covered > 0.4, "{covered} m in a second");
}

/// Two people 1.2 m apart, one at each side, can hold a lying body. Fails if they hinder it from
/// getting up, or hold it then.
#[test]
fn between_two_people_a_lying_body_gets_up_at_once_and_walks_out() {
    let solid = stone([open_ground()]);
    let beside = |_| vec![Somebody::at(-0.6, 0.), Somebody::at(0.6, 0.)];
    let mut walker = lying(&solid);
    walk(&mut walker, &solid, beside, NO_KEY, 20, 0.05);
    assert_eq!(walker.posture, Posture::Standing);
    walk(&mut walker, &solid, beside, NORTH, 20, 1.);
    assert!(walker.feet.z < -0.6, "{}", walker.feet);
}

/// Fails if whoever is on another storey counts, or somebody a step higher or lower does not.
#[test]
fn feet_above_a_head_are_inside_nobody_and_another_storey_does_not_count() {
    let solid = stone([open_ground()]);
    let grown = Somebody::at(0., -1.5);
    let child = Somebody::child(0., -1.5);
    for (somebody, stops) in [
        (child.clone().on_ground_at(-1.2), false),
        (child.on_ground_at(-0.3), true),
        (grown.clone().on_ground_at(-1.8), false),
        (grown.clone().on_ground_at(-1.7), true),
        (grown.clone().on_ground_at(0.3), true),
        (grown.on_ground_at(1.75), false),
    ] {
        let mut walker = walker_at(0., 0.);
        let one = |_| vec![somebody.clone()];
        walk(&mut walker, &solid, one, NORTH, 20, 2.);
        let height = somebody.stands.translation.y;
        assert_eq!(walker.feet.z > -1., stops, "at {height}: {}", walker.feet);
    }
}

/// What a landing on somebody ends in. Fails if they throw the body out, or hold it.
#[test]
fn whoever_came_down_onto_somebody_stands_there_and_every_way_leads_off() {
    let solid = stone([open_ground()]);
    let one = |_| vec![Somebody::at(0., 0.)];
    let way = walk(&mut walker_at(0., 0.), &solid, one, NO_KEY, 20, 1.);
    assert!(way.iter().all(|feet| *feet == Vec3::ZERO));
    for heading in all_round() {
        let mut walker = walker_at(0., 0.);
        walk(&mut walker, &solid, one, keys_for(heading), 20, 1.);
        assert!(walker.feet.length() > 1.3, "{heading}: {}", walker.feet);
    }
}

// 5. A child and a dog.

/// How far south of somebody at z = -3 a walk straight north stops.
fn stops_before_m(somebody: &Somebody) -> f32 {
    let solid = stone([open_ground()]);
    let mut walker = walker_at(0., 0.);
    walk(
        &mut walker,
        &solid,
        |_| vec![somebody.clone()],
        NORTH,
        20,
        3.,
    );
    walker.feet.z + 3.
}

/// Fails if a child or a dog is passed through, or if a dog is as short as it is wide.
#[test]
fn a_child_and_a_dog_stop_the_body_at_their_own_size() {
    let dog = Somebody::dog(0., -3.);
    let across = dog.clone().turned(FRAC_PI_2);
    for (somebody, stops_m) in [
        (Somebody::child(0., -3.), 0.3 + 0.21),
        (dog, 0.3 + 0.28 * 1.9),
        (across.clone(), 0.3 + 0.28),
    ] {
        let before_m = stops_before_m(&somebody);
        assert!((before_m - stops_m).abs() < NEARLY, "{before_m}, {stops_m}");
    }
    // Past the end of a dog that stands across the way: clear of its middle, not of its head.
    let solid = stone([open_ground()]);
    let mut walker = walker_at(0.7, 0.);
    walk(&mut walker, &solid, |_| vec![across.clone()], NORTH, 60, 4.);
    assert!(
        walker.feet.z < -4. && walker.feet.x > 0.8,
        "{}",
        walker.feet
    );
}

/// Fails if a new dog is longer or shorter than the posts that stand for it. Its tail does not count.
#[test]
fn a_dogs_posts_are_as_long_as_its_model() {
    const LONGEST_END_WITHIN_M: f32 = 0.05;
    /// The second dog's hind paw is 49.7 mm within its posts at its farthest.
    const EACH_END_WITHIN_M: f32 = 0.055;
    for file in ["dog01", "dog02"] {
        let model = RealDog::open(file);
        let mut dog = Somebody::dog(0., -3.);
        dog.who.reach_m = model.reach_m;
        // A walk north comes to the hindquarters of whoever looks north, and to a nose that looks south.
        let posts_m = [dog.clone(), dog.turned(PI)].map(|dog| stops_before_m(&dog) - 0.3);
        let model_m = model.ends_m();
        for (posts_m, model_m) in posts_m.into_iter().zip(model_m) {
            assert!(
                (posts_m - model_m).abs() < EACH_END_WITHIN_M,
                "{file}: {posts_m} for {model_m}"
            );
        }
        let [longest_posts_m, longest_model_m] =
            [posts_m, model_m].map(|[hind, nose]| hind.max(nose));
        assert!(
            (longest_posts_m - longest_model_m).abs() < LONGEST_END_WITHIN_M,
            "{file}: {longest_posts_m} for {longest_model_m}"
        );
    }
}

// 6. Who sits.

/// Fails if whoever sits counts only where they stood before the bench.
#[test]
fn somebody_who_sits_is_met_on_the_seat_and_before_it() {
    let sitter = Somebody::at(0., -3.);
    let from_behind_m = stops_before_m(&sitter.clone().sits());
    assert!((from_behind_m - APART_M - 0.3).abs() < NEARLY);
    let from_ahead_m = stops_before_m(&sitter.clone().turned(PI).sits());
    assert!((from_ahead_m - APART_M).abs() < NEARLY);
    assert!((stops_before_m(&sitter) - APART_M).abs() < NEARLY, "stands");
}

/// Fails if the city's scale, which a resident's sizes hold already, is counted twice.
#[test]
fn in_the_city_somebody_who_sits_is_met_at_three_units_to_the_metre() {
    let mut sitter = Somebody::at(0., -6.).sits();
    sitter.who.size = 3.;
    sitter.who.reach_m = 1.05;
    sitter.who.height_m = 5.4;
    let solid = stone([open_ground()]);
    let rules = WalkRules::trial();
    let among = AmongPeople::of(sitter.posts(), rules.body().radius_m, &solid);
    let north = Vec2::NEG_Y * 5.;
    let stopped = Footing::step(&among, Vec3::ZERO, north, rules.body(), rules.limits());
    // The seat is 0.9 behind z = -6, and the two bodies are 1.05 and 0.9 wide to a side.
    assert!((stopped.feet.z + 3.15).abs() < NEARLY, "{}", stopped.feet);
}

// All of it.

/// Fails if people far away change the walk by a single bit.
#[test]
fn with_nobody_near_a_step_is_the_stones_to_the_bit() {
    let solid = stone([
        open_ground(),
        wall(Vec2::new(-5., -0.5), Vec2::new(5., -0.5), 0., 3.),
        floor(0.2, Vec2::new(0.4, -0.5), Vec2::new(5., 5.)),
    ]);
    let far = posts_of(&[Somebody::at(3., 0.), Somebody::dog(-3., 1.)]);
    let rules = WalkRules::in_metres();
    let among = AmongPeople::of(far, rules.body().radius_m, &solid);
    let (body, limits) = (rules.body(), rules.limits());
    for heading in all_round() {
        for length in [0.01, 0.07, 0.225, 1.1] {
            let [with, without] = [
                Footing::step(&among, Vec3::ZERO, heading * length, body, limits),
                Footing::step(&solid, Vec3::ZERO, heading * length, body, limits),
            ];
            let bits = |feet: Vec3| feet.to_array().map(f32::to_bits);
            assert_eq!(bits(with.feet), bits(without.feet), "{heading} {length}");
            assert_eq!(with.blocked, without.blocked);
            assert_eq!(with.ground_normal, without.ground_normal);
        }
    }
}

/// From 0 to 1, spread evenly and always the same.
fn drawn(number: u16) -> f32 {
    (f32::from(number) * 0.618_034).fract()
}

/// Fails if any of 24 made-up crowds between two walls holds the body, shakes it or leads it
/// through a wall.
#[test]
fn in_made_up_crowds_between_walls_nobody_is_stuck_or_led_back_or_through_a_wall() {
    let mut nearest_to_a_wall = f32::MAX;
    for scene in 0..24_u16 {
        let draw = |nth: u16| drawn(1 + scene * 17 + nth);
        let people: Vec<Somebody> = (0..1 + scene % 5)
            .map(|one| {
                let [x, z] = [2 * one, 2 * one + 1].map(|nth| draw(nth) * 2.4 - 1.2);
                Somebody::at(x, z)
            })
            .collect();
        let walls = [11, 13].map(|nth| {
            let inwards = Vec2::from_angle(draw(nth) * TAU);
            (inwards, 0.32 + 0.5 * draw(nth + 1))
        });
        let faces = walls.map(|(inwards, away)| {
            let [middle, side] = [-inwards * away, inwards.perp() * 12.];
            wall(middle - side, middle + side, 0., 3.)
        });
        let solid = stone([open_ground(), faces[0], faces[1]]);
        let mut farthest = 0_f32;
        for heading in all_round() {
            let mut walker = walker_at(0., 0.);
            let keys = keys_for(heading);
            let way = walk(&mut walker, &solid, |_| people.clone(), keys, 20, 1.);
            assert!(led_back(&way, heading) < 1e-5, "scene {scene}, {heading}");
            for (inwards, away) in walls {
                let room = |feet: &Vec3| feet.xz().dot(inwards) + away;
                let least = way.iter().map(room).fold(f32::MAX, f32::min);
                nearest_to_a_wall = nearest_to_a_wall.min(least);
                assert!(
                    least > 0.3 - STONES_TOUCH,
                    "scene {scene}, {heading}: {least} m of 0.3 m to a wall"
                );
            }
            farthest = farthest.max(walker.feet.length());
        }
        assert!(farthest > 0.6, "scene {scene}: {farthest} m in a second");
    }
    println!("the body of 0.3 m came as near as {nearest_to_a_wall} m to a wall");
}

/// Somebody in the city's units, so far from the walker's feet.
fn stand_beside(app: &mut App, away: Vec3, visibility: Visibility) {
    let residents = ResidentRules::as_written().in_city(CityScale::shipped());
    let who = Resident {
        reach_m: residents.metres(0.35),
        ..crew_member(WalkerId(0), &residents)
    };
    let state: LifeState = crew_state(false, 0., 1., 1.);
    let stands = Transform::from_translation(feet(app) + away);
    app.world_mut().spawn((who, state, stands, visibility));
}

/// Fails if the walk does not ask for the people who are drawn, or asks for hidden ones, or if only
/// one of its two views does.
#[test]
fn in_the_game_the_walk_stops_at_somebody_shown_and_not_at_somebody_hidden() {
    for (visibility, from_own_eyes, covers) in [
        (Visibility::Inherited, false, 6. - 3. * APART_M),
        (Visibility::Inherited, true, 6. - 3. * APART_M),
        (Visibility::Hidden, false, 8.4),
    ] {
        let scratch = Scratch::new("foot-somebody");
        let (mut app, _) = trial(&scratch);
        begin(&mut app);
        if from_own_eyes {
            app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 0.;
        }
        stand_beside(&mut app, Vec3::NEG_Z * 6., visibility);
        let from = feet(&app);
        key(&mut app, KeyCode::KeyW, Pressed);
        updates(&mut app, 40);
        let covered = from.z - feet(&app).z;
        assert!((covered - covers).abs() < 0.02, "{visibility:?}: {covered}");
    }
}

/// Fails if somebody's side leads the body through the leaves: the way is turned after the walk has
/// asked for it, so the leaves have to be asked on every piece of it.
#[test]
fn along_the_shut_gate_nobody_leads_the_body_through_its_leaves() {
    let scratch = Scratch::new("foot-somebody-gate");
    let (mut app, _) = trial(&scratch);
    before_the_gate(&mut app);
    // Turned away from the gate, S leads to it.
    key(&mut app, KeyCode::KeyS, Pressed);
    updates(&mut app, 100);
    key(&mut app, KeyCode::KeyS, Released);
    let at_the_leaves = feet(&app);
    for side in [-4., 4.] {
        // A little farther from the leaves than the body, so that their side turns it to the gate.
        stand_beside(&mut app, Vec3::new(side, 0., 0.9), Visibility::Inherited);
    }
    for along in [KeyCode::KeyD, KeyCode::KeyA] {
        let from = feet(&app);
        key(&mut app, along, Pressed);
        updates(&mut app, 80);
        key(&mut app, along, Released);
        let to = feet(&app);
        assert!(to.z > at_the_leaves.z - 0.05, "{along:?}: {to}");
        assert!((to.x - from.x).abs() > 1.5, "it got to them: {to}");
    }
}

/// Fails if the key for lying down asks the stone alone.
#[test]
fn in_the_game_nobody_lies_down_onto_somebody() {
    let scratch = Scratch::new("foot-somebody-crawl");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    stand_beside(&mut app, Vec3::NEG_Z * 3.6, Visibility::Inherited);
    key(&mut app, KeyCode::ControlLeft, Pressed);
    updates(&mut app, 3);
    assert_eq!(posture(&app), Posture::Crouched);
}

/// Fails if a lying body that follows its eyes turns through somebody.
#[test]
fn in_the_game_a_lying_body_does_not_turn_through_somebody() {
    let scratch = Scratch::new("foot-somebody-turn");
    let (mut app, _) = trial(&scratch);
    begin(&mut app);
    app.world_mut().resource_mut::<OnFoot>().eye.arm_m = 0.;
    key(&mut app, KeyCode::ControlLeft, Pressed);
    updates(&mut app, 2);
    assert!(matches!(posture(&app), Posture::Lying(_)));
    let facing = |app: &App| app.world().resource::<OnFoot>().walker.facing;
    let before = facing(&app);
    // The eyes turn two radians to the left, and somebody stands halfway.
    let halfway = Quat::from_rotation_y(1.) * Vec3::NEG_Z * 3.6;
    stand_beside(&mut app, halfway, Visibility::Inherited);
    let mut walk = app.world_mut().resource_mut::<OnFoot>();
    walk.eye.turn(Vec2::X * -1000.);
    updates(&mut app, 100);
    let turned = facing(&app) - before;
    assert!((0.1..1.).contains(&turned), "{turned}");
}

// The jump.

const JUMP: Steering = Steering {
    jumps: true,
    ..NO_KEY
};

/// Fails if a jump goes through people, hangs on them, or throws the body back.
#[test]
fn a_running_jump_at_somebody_comes_down_before_or_beside_them() {
    let solid = stone([open_ground()]);
    for rate in RATES {
        for beside in [0., 0.03, 0.3, 0.6] {
            let one = Somebody::at(0., -3.);
            let still = |_: f32| vec![one.clone()];
            let mut walker = walker_at(beside, 0.);
            walk(&mut walker, &solid, still, RUN_NORTH, rate, 0.3);
            let jumps = Steering {
                jumps: true,
                ..RUN_NORTH
            };
            let way = walk(&mut walker, &solid, still, jumps, rate, 1.);
            let case = format!("{beside} m beside at {rate}: {}", walker.feet);
            assert_eq!(walker.posture, Posture::Standing, "{case}");
            assert!(walker.feet.y.abs() < NEARLY, "{case}");
            assert!(way.iter().any(|feet| feet.y > 0.6), "{case}: it jumped");
            assert_eq!(led_back(&way, Vec2::NEG_Y), 0., "{case}");
            for feet in &way {
                assert!(one.away_from(*feet) > APART_M - NEARLY, "{case}: {feet}");
            }
            assert_eq!(walker.feet.z < -3.5, beside > 0.1, "{case}");
        }
    }
}

/// Fails if feet over a head count as inside somebody.
#[test]
fn a_running_jump_leads_over_somebody_low() {
    let solid = stone([open_ground()]);
    for rate in RATES {
        let mut low = Somebody::dog(0., -2.6);
        low.who.height_m = 0.35;
        low.who.reach_m = 0.15;
        let still = |_: f32| vec![low.clone()];
        let mut walker = walker_at(0., 0.);
        walk(&mut walker, &solid, still, RUN_NORTH, rate, 0.3);
        let jumps = Steering {
            jumps: true,
            ..RUN_NORTH
        };
        walk(&mut walker, &solid, still, jumps, rate, 0.9);
        assert!(walker.feet.z < -3.2, "{rate}: {}", walker.feet);
        assert!(walker.feet.x.abs() < NEARLY, "{rate}: {}", walker.feet);
    }
}

/// Fails if people hold somebody up in the air, or hold them after they came down.
#[test]
fn whoever_jumps_in_a_crowd_comes_down_in_time_and_gets_out() {
    let solid = stone([open_ground()]);
    let ring: Vec<_> = all_round()
        .map(|out| Somebody::at(out.x * 0.6, out.y * 0.6))
        .collect();
    for rate in RATES {
        for keys in [
            JUMP,
            Steering {
                jumps: true,
                ..NORTH
            },
        ] {
            let mut walker = walker_at(0., 0.);
            walk(&mut walker, &solid, |_| ring.clone(), keys, rate, 0.8);
            assert_eq!(walker.posture, Posture::Standing, "{rate}: {}", walker.feet);
            assert!(walker.feet.y.abs() < NEARLY, "{rate}: {}", walker.feet);
            assert!(way_out_m(walker.feet, &solid, &ring) > 0.9, "{rate}");
        }
    }
}

/// Fails if somebody who steps under a jump keeps the body from the ground or from going on.
#[test]
fn whoever_comes_down_onto_somebody_stands_and_walks_out() {
    let solid = stone([open_ground()]);
    let comes = |seconds: f32| vec![Somebody::at(0.1, (-2. + 3. * seconds).min(0.))];
    for rate in RATES {
        let mut walker = walker_at(0., 0.);
        walk(&mut walker, &solid, comes, JUMP, rate, 0.8);
        assert_eq!(walker.posture, Posture::Standing);
        assert!(walker.feet.length() < NEARLY, "{rate}: {}", walker.feet);
        let away = keys_for(Vec2::NEG_X);
        walk(&mut walker, &solid, |_| comes(9.), away, rate, 1.);
        assert!(walker.feet.x < -1., "{rate}: {}", walker.feet);
    }
}

/// A dog of the street life with its own model.
struct RealDog {
    file: &'static str,
    model: Skeleton,
    tail: [usize; 2],
    hips_ahead_m: f32,
    height_m: f32,
    reach_m: f32,
}

impl RealDog {
    fn open(file: &'static str) -> Self {
        let rules = ResidentRules::as_written();
        let figure = rules.figures.iter().find(|figure| figure.file == file);
        let figure = figure.expect("a dog of the street life");
        let model = Skeleton::open(file);
        let first = model.joints_m(&model.locals("Walk", 0.));
        let hips = ["Hind.L", "Hind.R"].map(|name| first[model.joint(name)].z);
        Self {
            file,
            tail: ["Tail", "TailTip"].map(|name| model.joint(name)),
            hips_ahead_m: hips[0].min(hips[1]),
            height_m: figure.height_m,
            reach_m: figure.reach_m,
            model,
        }
    }

    /// Its posts when it stands so, `size` times as large as its model.
    fn posts(&self, size: f32, stands: Transform) -> Vec<Post> {
        let mut dog = Somebody::dog(0., 0.);
        dog.who.height_m = self.height_m * size;
        dog.who.reach_m = self.reach_m * size;
        dog.stands = stands;
        dog.posts()
    }

    /// What the tail alone holds. Traces of its weight reach to the hind paws, so the weight does not
    /// tell by itself: a tail is also behind the hips and off the ground where the file has it.
    fn is_tail(&self, point: &SkinPoint) -> bool {
        point.held_by(&self.tail) > 0.5
            && point.bound_m.z < self.hips_ahead_m
            && point.bound_m.y > 0.1
    }

    /// Its skin at each key of `clip`, in the model's metres and looking along -Z as whoever stands
    /// unturned does, with whether the point is of the tail.
    fn skins(&self, clip: &str) -> impl Iterator<Item = Vec<(Vec3, bool)>> {
        let keys_s = self.model.key_times_s(clip).into_iter();
        keys_s.map(move |at_s| {
            let skin = self.model.skin(&self.model.locals(clip, at_s)).into_iter();
            skin.map(|point| {
                let Vec3 { x, y, z } = point.at_m;
                (Vec3::new(-x, y, -z), self.is_tail(&point))
            })
            .collect()
        })
    }

    /// How far its hindquarters and its nose reach from its middle at any key of its clips.
    fn ends_m(&self) -> [f32; 2] {
        let skins = ["Walk", "Play", "Idle"].map(|clip| self.skins(clip).flatten());
        let body = skins.into_iter().flatten().filter(|(_, is_tail)| !is_tail);
        body.fold([0.0_f32; 2], |[hind_m, nose_m], (at, _)| {
            [hind_m.max(at.z), nose_m.max(-at.z)]
        })
    }
}

fn past_all_m(posts: &[Post], at: Vec3) -> f32 {
    let out = posts.iter().map(|post| post.past_m(at.xz()));
    out.fold(f32::INFINITY, f32::min)
}

/// From its nose to the root of its tail a dog on level ground is within the posts that stop the
/// player, whatever it does. Only a heel of the first dog, lifted in mid-stride, is out by 1.2 mm.
#[test]
fn a_dogs_posts_hold_it_from_its_nose_to_the_root_of_its_tail() {
    /// How far the skin is out of the posts at the worst key of each clip, less than 0 within them.
    const OUT_M: [(&str, [(&str, f32); 3]); 2] = [
        (
            "dog01",
            [("Walk", 0.00122), ("Play", -0.00115), ("Idle", -0.00091)],
        ),
        (
            "dog02",
            [("Walk", -0.00912), ("Play", -0.0013), ("Idle", -0.00073)],
        ),
    ];
    const MEASURED_WITHIN_M: f32 = 0.0002;
    const LIFTED_M: f32 = 0.03;
    let rules = ResidentRules::as_written();
    let dogs = rules
        .figures
        .iter()
        .filter(|figure| figure.kind == Kind::Dog);
    assert_eq!(dogs.count(), OUT_M.len());
    for (file, clips) in OUT_M {
        let dog = RealDog::open(file);
        let posts = dog.posts(1., Transform::IDENTITY);
        for (clip, measured_m) in clips {
            let (mut body_m, mut tail_m) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
            for (at, is_tail) in dog.skins(clip).flatten() {
                let out_m = past_all_m(&posts, at);
                if is_tail {
                    tail_m = tail_m.max(out_m);
                    continue;
                }
                body_m = body_m.max(out_m);
                assert!(
                    out_m <= 0. || at.y > LIFTED_M,
                    "{file} {clip}: {at} is {out_m} m out near the ground"
                );
            }
            assert!(
                (body_m - measured_m).abs() < MEASURED_WITHIN_M,
                "{file} {clip}: {body_m} m out of the posts, not {measured_m}"
            );
            assert!(tail_m > 0.05, "{file} {clip}: no tail, {tail_m}");
        }
    }
}

/// On the great stair, up and down, and on a street's slope, in the city's units: its paws and its
/// nose are within the posts, and no part is far over or under those that hold it.
#[test]
fn a_leaning_dogs_posts_hold_its_nose_and_its_paws() {
    const CITY_UNITS_PER_M: f32 = 3.;
    const STAIR: f32 = 0.3;
    /// In real metres.
    const MOST_PAST_THE_ENDS_M: f32 = 0.05;
    for file in ["dog01", "dog02"] {
        let dog = RealDog::open(file);
        for grade in [STAIR, 0.15, -0.15, -STAIR] {
            let stands = Transform::from_xyz(40., 70., -90.)
                .with_rotation(Quat::from_rotation_y(0.8) * Quat::from_rotation_x(grade.atan()));
            let posts = dog.posts(CITY_UNITS_PER_M, stands);
            let upright = Transform::from_translation(stands.translation)
                .with_rotation(Quat::from_rotation_y(0.8));
            let upright = dog.posts(CITY_UNITS_PER_M, upright);
            let mut past_upright_m = f32::NEG_INFINITY;
            for clip in ["Walk", "Play", "Idle"] {
                for (at, is_tail) in dog.skins(clip).flatten() {
                    if is_tail {
                        continue;
                    }
                    let at = stands.transform_point(at * CITY_UNITS_PER_M);
                    past_upright_m =
                        past_upright_m.max(past_all_m(&upright, at) / CITY_UNITS_PER_M);
                    let holding = posts.iter().filter(|post| post.past_m(at.xz()) <= 0.);
                    let past_ends = holding.map(|post| post.past_its_ends_m(at.y));
                    let past_ends_m = past_ends.fold(f32::INFINITY, f32::min) / CITY_UNITS_PER_M;
                    assert!(
                        past_ends_m < MOST_PAST_THE_ENDS_M,
                        "{} {clip} at {grade}: {at} is {past_ends_m} m past, {} m out",
                        dog.file,
                        past_all_m(&posts, at) / CITY_UNITS_PER_M
                    );
                }
            }
            // Without the lean the nose is out where the way leads down the stair.
            assert!(
                grade > -STAIR || past_upright_m > 0.08,
                "{file}: {past_upright_m} m"
            );
        }
    }
}
