//! Wild rock and the railed stairs, where the owner found no climb
//! (30/12/2026). Each try starts on
//! the ground under the camera's focus of the owner's recording; the sweep
//! prints the stone ahead and what refused.
use super::*;
use crate::home::on_foot::{
    city_doors,
    climb::{ClimbRefusal, take_refusals},
    fixtures::MovingSolids,
    ground::{CityPins, Ground},
    walker::{ANY_VELOCITY, direction_of},
};
use bevy::tasks::block_on;
use std::{mem::discriminant, time::Instant};

mod low_obstacles;
mod side_flights;
mod straight_over;

const ROOT: f32 = 1600.;
const FRAME_S: f32 = 1. / 60.;

#[derive(Clone, Copy, Debug)]
enum Keys {
    Space,
    WalkIn,
    SpaceWhileWalking,
    SpaceAtARun,
    SpaceAfterWalkingIn,
}

impl Keys {
    /// So long W leads into the obstacle, and so long after the start of it Space follows.
    const WALKS_IN: u32 = 36;
    const STANDS_BY: u32 = 66;

    fn at(self, frame: u32) -> Steering {
        let (walks, jumps) = match self {
            Self::Space => (false, frame == 0),
            Self::WalkIn => (true, false),
            Self::SpaceWhileWalking => (true, frame == 30),
            Self::SpaceAtARun => (true, frame == 12),
            Self::SpaceAfterWalkingIn => (frame < Self::WALKS_IN, frame == Self::STANDS_BY),
        };
        Steering {
            forward: f32::from(walks),
            runs: matches!(self, Self::SpaceAtARun),
            jumps,
            ..default()
        }
    }
}

/// The block the owner jumped at, head high with a rounded lip.
const ROCK: Vec3 = Vec3::new(-142.27, 1611.7, -33.9);
/// The way the owner looked at it: toward -x.
const INTO_THE_ROCK: f32 = std::f32::consts::FRAC_PI_2;

/// The railing on the stairs, chest high over a wall.
const RAIL: Vec3 = Vec3::new(-99.64, 1617.1, 77.62);
const INTO_THE_RAIL: f32 = 0.;

/// Upper court in the recording. The rail runs north to south. Its
/// 1.09375 city units of depth leave just over 36 cm for the boots.
const COURT: Vec3 = Vec3::new(-99.6, ROOT + 16.4, -51.);
const EAST: f32 = -std::f32::consts::FRAC_PI_2;
/// From the same rail in front of the south leaf of the raised door.
const SILL: Vec3 = Vec3::new(-98.14, ROOT + 19.5, -170.3);

#[test]
#[ignore = "opens the installed R21 rock and both fitted skins"]
fn independent_reach_takes_the_rounded_rock_without_cutting_through_it() {
    check_pulls((ROCK, INTO_THE_ROCK), Hands::Hang, 1.);
}

#[test]
#[ignore = "opens the installed R19 cells and the local trial of the surveyor"]
fn space_takes_the_railing_on_the_stairs() {
    let front = space_at("railing", RAIL, INTO_THE_RAIL);
    assert!(front.climbed, "Space climbs nothing: {:?}", front.refused);
}

/// What one try of the keys came to: whether it climbed, and each kind of
/// refusal with how often it came.
struct Tried {
    climbed: bool,
    refused: Vec<(ClimbRefusal, u32)>,
}

/// Tries eight facings at `focus`, printing what is ahead and what refused, and
/// tells how Space went at the one the owner looked in.
fn space_at(name: &str, focus: Vec3, into: f32) -> Tried {
    let rules = WalkRules::trial();
    let (app, _file) = loaded(Source::Tidewarden);
    let surveyor = app.world().resource::<OnFoot>().walker;
    assert!(surveyor.has_climb && surveyor.balance.ready);
    let stone = installed_stone(focus);
    let feet = feet_under(&stone, focus, &rules);
    println!("PLACE {name}: focus {focus}, feet {feet}");
    let mut front = None;
    for eighth in 0..8_u8 {
        let yaw = f32::from(eighth) * std::f32::consts::FRAC_PI_4;
        print_the_stone_ahead(&stone, feet, yaw, &rules);
        for keys in [Keys::Space, Keys::WalkIn, Keys::SpaceWhileWalking] {
            let start = Walker {
                feet,
                facing: yaw,
                ..surveyor
            };
            let tried = try_keys(start, keys, &stone, &rules);
            if matches!(keys, Keys::Space) && yaw == into {
                front = Some(tried);
            }
        }
    }
    front.expect("the owner looked along one of the eight facings")
}

/// The floor behind the start is level for this far.
const RUN_UP_M: f32 = 1.;

/// At a slant either way and at a run, the rail is found as from standing.
#[test]
#[ignore = "opens the installed R19 cells and the local trial of the surveyor"]
fn space_takes_the_railing_at_a_slant_and_at_a_run() {
    use std::f32::consts::{FRAC_PI_4, TAU};
    let rules = WalkRules::trial();
    let (app, _file) = loaded(Source::Tidewarden);
    let surveyor = app.world().resource::<OnFoot>().walker;
    let stone = installed_stone(RAIL);
    let feet = feet_under(&stone, RAIL, &rules);
    let back = feet + Vec3::new(0., 0.5, RUN_UP_M) * rules.scale.metres(1.);
    let missed: Vec<String> = [
        (FRAC_PI_4, feet, Keys::SpaceWhileWalking),
        (TAU - FRAC_PI_4, feet, Keys::SpaceWhileWalking),
        (
            INTO_THE_RAIL,
            feet_under(&stone, back, &rules),
            Keys::SpaceAtARun,
        ),
    ]
    .into_iter()
    .filter_map(|(yaw, feet, keys)| {
        let start = Walker {
            feet,
            facing: yaw,
            ..surveyor
        };
        let tried = try_keys(start, keys, &stone, &rules);
        (!tried.climbed)
            .then(|| format!("yaw {:.0} {keys:?}: {:?}", yaw.to_degrees(), tried.refused))
    })
    .collect();
    assert!(missed.is_empty(), "{missed:#?}");
}

/// Compare the fitted animation before and after the ground and wall
/// corrections on the same display update, including the first JumpAir blend.
#[test]
#[ignore = "uses the installed moves and the private Roadside skin"]
fn flat_takeoffs_keep_the_exact_fitted_jump_on_both_figures() {
    #[derive(Default, Resource)]
    struct BeforeContact(Vec<Transform>);

    fn capture(
        walk: Res<OnFoot>,
        skins: Query<(&Skin, Option<&motion::Motion>)>,
        transforms: Query<&mut Transform>,
        mut before: ResMut<BeforeContact>,
    ) {
        let (skin, motion) = skins.get(walk.figure).unwrap();
        before.0 = match motion {
            Some(source) => source.read(skin, &transforms),
            None => skin.read(&transforms),
        }
        .unwrap();
    }

    let bits = |pose: &Transform| {
        (
            pose.translation.to_array().map(f32::to_bits),
            pose.rotation.to_array().map(f32::to_bits),
            pose.scale.to_array().map(f32::to_bits),
        )
    };
    for source in [Source::Tidewarden, Source::Missing] {
        let (mut app, _file) = loaded(source);
        app.init_resource::<BeforeContact>().add_systems(
            PostUpdate,
            capture.after(AnimationSystems).before(scene::pose),
        );
        for rate in [20_u16, 60, 144] {
            prepare(&mut app, square());
            let dt = 1. / f32::from(rate);
            for tick in 0..(0.20 / dt).ceil() as u32 {
                frame_of(
                    &mut app,
                    Steering {
                        jumps: tick == 0,
                        ..default()
                    },
                    dt,
                );
                let world = app.world();
                let walk = world.resource::<OnFoot>();
                assert!(matches!(walk.walker.posture, Posture::InTheAir(_)));
                let skin = world.get::<Skin>(walk.figure).unwrap();
                let raw = &world.resource::<BeforeContact>().0;
                assert_eq!(raw.len(), skin.nodes.len());
                for (&joint, expected) in skin.nodes.iter().zip(raw) {
                    let actual = world.get::<Transform>(joint).unwrap();
                    assert_eq!(
                        bits(actual),
                        bits(expected),
                        "{source:?} at {rate} Hz, tick {tick}, joint {joint:?}"
                    );
                }
            }
        }
    }
}

/// Over the rail to the stair behind it, about 1.1 m above the start, with
/// both figures and at three picture rates.
#[test]
#[ignore = "opens the installed R19 cells and the local trial of the surveyor"]
fn the_way_over_the_railing_stays_out_of_the_stone() {
    check_pulls((RAIL, INTO_THE_RAIL), Hands::Hang, 0.9);
}

#[test]
#[ignore = "opens the installed R21 upper court and both fitted skins"]
fn climb_finish_stays_on_the_upper_court_rail() {
    check_pulls((COURT, EAST), Hands::PullAtOnce, 1.04);
}

#[test]
#[ignore = "opens the installed door 016 and both fitted skins"]
fn independent_reach_from_the_rail_to_the_raised_door() {
    check_pulls((SILL, EAST), Hands::Hang, 1.85);
}

/// The skin check uses only the permanent stone. In play the door starts
/// shut, opens as the walker rises and stays beside the last standing place.
#[test]
#[ignore = "opens the installed city, door hinges and both fitted skins"]
fn the_raised_door_opens_during_a_pull_and_allows_the_next_step() {
    check_raised_door(1.5);
}

#[test]
#[ignore = "opens the installed city, door hinges and both fitted skins"]
fn the_raised_door_waits_while_the_walker_hangs_at_its_sill() {
    check_raised_door(4.5);
}

fn check_raised_door(pull_s: f32) {
    let rules = WalkRules::trial();
    for source in [Source::Tidewarden, Source::Missing] {
        let (app, _file) = loaded(source);
        let ready = app.world().resource::<OnFoot>().walker;
        // Opening tiles uses the task pool installed by MinimalPlugins.
        let stone = installed_stone(SILL);
        let feet = feet_under(&stone, SILL, &rules);
        for rate in [20_u16, 60, 144] {
            let mut world = door_world(ready, feet, EAST);
            assert!(!world.resource::<city_doors::CityDoors>().is_open(16));
            let dt = 1. / f32::from(rate);
            let tick = |s: f32| (s * f32::from(rate)).round() as u32;
            let pull = tick(pull_s);
            let step = tick(pull_s + 2.5);
            let enter = tick(pull_s + 2.75);
            let mut held = 0;
            let mut rest = None;
            take_refusals();
            for frame in 0..tick(pull_s + 3.75) {
                city_doors::tests::advance(&mut world, dt);
                if frame == pull {
                    let w = world.resource::<OnFoot>().walker;
                    assert!(crate::home::on_foot::hanging(world.resource::<OnFoot>()));
                    assert!(
                        world.resource::<city_doors::CityDoors>().is_open(16),
                        "{source:?} at {rate} Hz, door shut at {pull_s} s, feet {:?}",
                        w.feet
                    );
                }
                // Land beside the right jamb, then turn into the middle of
                // the doorway before walking between the open leaves.
                let keys = Steering {
                    jumps: frame == tick(0.27),
                    forward: f32::from((pull..pull + 2).contains(&frame) || frame >= enter),
                    right: -f32::from((step..enter).contains(&frame)),
                    ..default()
                };
                let w = among_doors(&mut world, &stone, keys, EAST, dt);
                held += u32::from(crate::home::on_foot::hanging(world.resource::<OnFoot>()));
                if frame == step - 1 {
                    let notes = take_refusals();
                    assert!(
                        held > tick(0.4)
                            && w.posture == Posture::Standing
                            && (-96.9..-95.75).contains(&w.feet.x)
                            && rules.scale.real(w.feet.y - feet.y) > 1.85,
                        "{source:?} at {rate} Hz, held {held}, {w:?}, {:?}",
                        &notes[..notes.len().min(12)]
                    );
                    assert!(world.resource::<city_doors::CityDoors>().is_open(16));
                    rest = Some(w.feet);
                }
            }
            let inside = world.resource::<OnFoot>().walker.feet;
            assert!(
                inside.x > -94. && inside.y > rest.unwrap().y,
                "{source:?} at {rate} Hz, sill {rest:?}, next step {inside:?}"
            );
        }
    }
}

fn door_world(ready: Walker, feet: Vec3, facing: f32) -> World {
    let mut world = city_doors::tests::installed("detail", ROOT);
    let mut walk = OnFoot::at(feet, Vec2::ZERO);
    walk.walker = Walker {
        feet,
        facing,
        ..ready
    };
    walk.active = true;
    world.insert_resource(walk);
    world
}

fn among_doors(world: &mut World, stone: &Stone, keys: Steering, yaw: f32, dt: f32) -> Walker {
    let walk = world.resource::<OnFoot>();
    let rules = walk.rules;
    let mut w = walk.walker;
    let solid = world.resource::<MovingSolids>().around(w.feet, stone);
    w.follow_keys(keys, yaw, &solid, &rules);
    let way = w.pace(keys, yaw, ANY_VELOCITY, &rules, dt);
    w.step(&solid, way, &rules, dt);
    w.settle(dt);
    world.resource_mut::<OnFoot>().walker = w;
    world.resource_mut::<MovingSolids>().settle();
    w
}

/// At 60 and 144 Hz the original R25 apron caught the returning walker
/// at south 210.30. Entry alone, or checking only at 20 Hz, missed it.
#[test]
#[ignore = "opens the installed city, door 001 and the surveyor"]
fn stair_pavilion_walk_from_the_stair_and_back() {
    let (app, _file) = loaded(Source::Tidewarden);
    let ready = app.world().resource::<OnFoot>().walker;
    let outside = Vec3::new(70.9, ROOT + 11.55, 210.5137);
    let stone = installed_stone(outside);
    let feet = feet_under(&stone, outside, &WalkRules::trial());
    for hz in [20_u16, 60, 144] {
        let dt = 1. / f32::from(hz);
        let mut world = door_world(ready, feet, 0.);
        for inbound in [true, false] {
            let yaw = if inbound { 0. } else { std::f32::consts::PI };
            let mut arrived = false;
            let mut lowest = f32::INFINITY;
            for frame in 0..4 * hz {
                city_doors::tests::advance(&mut world, dt);
                let keys = Steering {
                    forward: f32::from(frame >= hz && !arrived),
                    ..default()
                };
                let w = among_doors(&mut world, &stone, keys, yaw, dt);
                assert!(!matches!(w.posture, Posture::InTheAir(_)), "{w:?}");
                if (209.35..210.8).contains(&w.feet.z) && frame >= hz {
                    lowest = lowest.min(w.feet.y);
                }
                arrived |= if inbound {
                    w.feet.z <= 205.15
                } else {
                    w.feet.z >= 210.52
                };
                if arrived && w.velocity_m_s == Vec2::ZERO {
                    break;
                }
            }
            let w = world.resource::<OnFoot>().walker;
            println!(
                "Door 001 at {hz} Hz, inbound {inbound}, feet {:?}, minimum {lowest}",
                w.feet
            );
            assert!(
                arrived && lowest.is_finite() && lowest >= ROOT + 10.9,
                "door 001 at {hz} Hz, inbound {inbound}, {w:?}"
            );
            assert_eq!(w.posture, Posture::Standing);
            assert!(world.resource::<city_doors::CityDoors>().is_open(1));
        }
    }
}

fn check_pulls(place: (Vec3, f32), hands: Hands, rise_m: f32) {
    let failures: Vec<String> = [Source::Tidewarden, Source::Missing]
        .into_iter()
        .flat_map(|source| [20_u16, 60, 144].map(|rate| (source, rate)))
        .filter_map(|(source, rate)| {
            pull_up_at(source, rate, place, hands, rise_m)
                .err()
                .map(|why| format!("{source:?} at {rate} Hz: {why}"))
        })
        .collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// What the hands do with a lip: a low one they only pass.
#[derive(Clone, Copy, PartialEq)]
enum Hands {
    Hang,
    PullAtOnce,
}

/// Jumps at `focus` facing `yaw`, pulls up and checks that the walker comes
/// to stand at least `rise_m` higher with the skin out of the stone.
fn pull_up_at(
    source: Source,
    rate: u16,
    (focus, yaw): (Vec3, f32),
    hands: Hands,
    rise_m: f32,
) -> Result<(), String> {
    let rules = WalkRules::trial();
    let (mut app, _file) = loaded(source);
    let sampled = Soles::sample(app.world_mut(), f32::INFINITY);
    let whole = Soles::thinned(app.world_mut(), f32::INFINITY, usize::MAX);
    let stone = installed_stone(focus);
    let feet = feet_under(&stone, focus, &rules);
    let ahead = direction_of(yaw).extend(0.).xzy();
    let mut probe = SkinProbe::new(&stone, feet, ahead, &rules);
    probe.closed_door = focus == SILL;
    app.insert_resource(stone);
    {
        let mut walk = app.world_mut().resource_mut::<OnFoot>();
        let reach = walk.walker.balance.reach;
        walk.rules = rules;
        walk.walker = Walker {
            feet,
            facing: yaw,
            has_climb: true,
            ..default()
        };
        walk.walker.balance.ready = true;
        walk.walker.balance.reach = reach;
    }
    let limbs = limbs(app.world(), &sampled);
    let dt = 1. / f32::from(rate);
    let at = |seconds: f32| (seconds * f32::from(rate)).round() as u32;
    let (press, pull) = (at(0.27), at(1.5));
    let mut held = 0;
    let mut contact = None;
    take_refusals();
    let mut limb_deepest = [(0_f32, press); 4];
    let mut takeoff = Vec::new();
    let mut worst: Vec<(f32, u32, Vec<Mat4>)> = Vec::new();
    for tick in 0..at(5.) {
        frame_of(
            &mut app,
            Steering {
                jumps: tick == press,
                forward: f32::from((pull..pull + 2).contains(&tick) && held > 0),
                ..default()
            },
            dt,
        );
        let world = app.world();
        let walk = world.resource::<OnFoot>();
        held += u32::from(crate::home::on_foot::hanging(walk));
        if matches!(walk.walker.posture, Posture::Climbing(c) if c.landed()) {
            contact.get_or_insert(walk.walker.feet);
        }
        if let Some(at) = contact
            && walk.walker.feet != at
        {
            return Err(format!(
                "stepped from {at:?} to {:?} with W released",
                walk.walker.feet
            ));
        }
        if tick < press {
            continue;
        }
        let stone = world.resource::<Stone>();
        let mut deepest = 0_f32;
        for (i, p) in sampled.displayed(world).enumerate() {
            let depth = probe.depth_in_stone(stone, p);
            deepest = deepest.max(depth);
            if let Some(limb) = limbs[i]
                && depth > limb_deepest[limb].0
            {
                limb_deepest[limb] = (depth, tick);
            }
        }
        let frame = (deepest, tick, sampled.palette(world));
        // A step can catch the outgoing boot for just one update. Check
        // every vertex there even if the pull has six deeper contacts.
        if tick <= press + 1 {
            takeoff.push(frame);
            continue;
        }
        worst.push(frame);
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        worst.truncate(6);
    }
    let w = app.world().resource::<OnFoot>().walker;
    let rose = rules.scale.real(w.feet.y - feet.y);
    let stone = app.world().resource::<Stone>();
    let mut deepest = 0_f32;
    for (seen, tick, palette) in takeoff.into_iter().chain(worst) {
        let (all, index, point) = whole
            .placed(palette)
            .enumerate()
            .map(|(i, p)| (probe.depth_in_stone(stone, p), i, p))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .expect("the loaded skin has vertices");
        let joint = strongest_joint(&whole, &whole.points[index]);
        let name = app.world().get::<Name>(joint).expect("named skin joint");
        let offset = (point - feet) / rules.scale.metres(1.);
        let forward = offset.dot(ahead);
        let side = offset.dot(Vec3::Y.cross(ahead));
        println!(
            "PULL {source:?} {rate} Hz tick {tick}: sampled {seen:.4} m, all points {all:.5} m, \
             joint {name}, vertex {index}, height {:.5}, ahead {forward:.5}, side {side:.5}, world {point:?}",
            offset.y
        );
        deepest = deepest.max(all);
    }
    for (name, (depth, tick)) in LIMBS.iter().zip(limb_deepest) {
        println!("PULL {source:?} {rate} Hz {name}: {depth:.5} m at tick {tick}");
        deepest = deepest.max(depth);
    }
    println!(
        "PULL {source:?} {rate} Hz held {held} pictures, rose {rose:.3} m, posture {:?}, deepest {deepest:.4} m",
        w.posture
    );
    let held_right = match hands {
        Hands::Hang => held > at(0.4),
        Hands::PullAtOnce => held == 0,
    };
    if !held_right {
        let notes = take_refusals();
        return Err(format!(
            "the hands held {held} pictures: {:?}",
            &notes[..notes.len().min(12)]
        ));
    }
    if contact.is_none() || w.posture != Posture::Standing || rose <= rise_m {
        return Err(format!("ended {:?}, {rose} m up", w.posture));
    }
    if focus == COURT && !(-98.55..-97.45).contains(&w.feet.x) {
        return Err(format!("left the top at {:?}", w.feet));
    }
    if focus == SILL && !(-96.9..-95.75).contains(&w.feet.x) {
        return Err(format!("missed the sill at {:?}", w.feet));
    }
    if deepest > 0.035 {
        return Err(format!("{deepest} m of skin in the stone"));
    }
    Ok(())
}

const LIMBS: [&str; 4] = ["left hand", "right hand", "left boot", "right boot"];

pub(super) fn strongest_joint(skin: &Soles, point: &Sample) -> Entity {
    let strongest = (0..4)
        .max_by(|&a, &b| point.weights[a].total_cmp(&point.weights[b]))
        .expect("four joints");
    skin.joints[usize::from(point.bones[strongest])].0
}

/// Which of `LIMBS` carries each point of `skin`, by the joint that pulls it
/// hardest: a hand or foot, or a joint beyond one.
fn limbs(world: &World, skin: &Soles) -> Vec<Option<usize>> {
    let actor = world.resource::<OnFoot>().figure;
    let figure = world.get::<Skin>(actor).unwrap();
    let layout = figure.layout();
    let ends = [
        layout.arms[0],
        layout.arms[1],
        layout.legs[0],
        layout.legs[1],
    ]
    .map(|chain| figure.nodes[chain[2]]);
    let limb_of = |mut joint: Entity| -> Option<usize> {
        loop {
            if let Some(limb) = ends.iter().position(|&end| end == joint) {
                return Some(limb);
            }
            joint = world.get::<ChildOf>(joint)?.parent();
        }
    };
    skin.points
        .iter()
        .map(|point| limb_of(strongest_joint(skin, point)))
        .collect()
}

/// The local triangles are fixed for the duration of this jump. The
/// exposed edges of a stair can be much nearer than a ball probe's radius.
struct SkinProbe {
    space: terrain::Space,
    patch: avian3d::prelude::Collider,
    ahead: Vec3,
    closed_door: bool,
}

impl SkinProbe {
    fn new(stone: &Stone, feet: Vec3, ahead: Vec3, rules: &WalkRules) -> Self {
        let space = terrain::Space {
            origin: feet,
            unit: rules.scale.metres(1.),
        };
        Self {
            space,
            patch: terrain::contact_patch(stone, space),
            ahead,
            closed_door: false,
        }
    }

    /// How deep `p` is in the stone. A sole that touches a tread below a handrail reads as deep as
    /// the tread is wide. What is clear a hair higher is no deeper than that hair.
    fn depth_in_stone(&self, stone: &Stone, p: Vec3) -> f32 {
        const HAIR_M: f32 = 0.002;
        let depth = self.depth_at(stone, p);
        if depth <= HAIR_M {
            return depth;
        }
        let higher = p + Vec3::Y * HAIR_M * self.space.unit;
        depth.min(self.depth_at(stone, higher) + HAIR_M)
    }

    /// Check the top and the approaching face first. When the point is
    /// inside, cast from the skin to both sides to find a nearer exit.
    fn depth_at(&self, stone: &Stone, p: Vec3) -> f32 {
        const BACK_M: f32 = 0.02;
        let ground = self.space.origin.y;
        let m = |v| v * self.space.unit;
        // A closed panel can continue above the vertical probe. Check
        // it from the exposed side as well, including hands above the sill.
        // On this fixture all geometry above the sill is behind that face.
        if self.closed_door && p.y > ROOT + 25.32 && p.x > -96.9 {
            let from = p.with_x(-97.);
            let way = stone.ball_way(from, p, m(0.001));
            return (1. - way) * (p.x - from.x) / self.space.unit;
        }
        let roof = ground + m(3.);
        // Let the vertical ray find the actual tread below the point.
        // Ending it at the skin can miss that tread and make floor()'s
        // crack-filling ball pick the edge of a higher neighbour instead.
        let below = p.y - m(0.3);
        let over = (roof - below).max(0.);
        let Some((top, _)) = stone.floor(p.with_y(roof), 0., over) else {
            return 0.;
        };
        let under = (top - p.y) / self.space.unit;
        if under <= 0. {
            return 0.;
        }
        let outside = p - self.ahead * m(1.);
        let way = stone.ball_way(outside, p, m(0.001));
        let depth = if way < 1. {
            under.min(1. - way)
        } else if p.y < ground + m(0.3) {
            // With no face ahead, only count a boot below the nearby ground.
            // A coping over empty air can be the highest top on the first ray.
            let low = ground + m(0.3);
            let under = |p: Vec3| {
                stone
                    .floor(p.with_y(low), 0., low - below)
                    .map_or(0., |(floor, _)| (floor - p.y) / self.space.unit)
            };
            // Just before a kerb floor() finds the kerb's top. Somebody who is
            // clear a little way back is no deeper than that way.
            if under(p - self.ahead * m(BACK_M)) > 0. {
                under(p)
            } else {
                under(p).min(BACK_M)
            }
        } else {
            return 0.;
        };
        if depth <= 0. {
            return 0.;
        }
        let from = self.space.metres(p);
        let side = Vec3::Y.cross(self.ahead);
        let exit = |dir: Vec3| {
            self.patch
                .cast_ray(Vec3::ZERO, Quat::IDENTITY, from, dir, depth, false)
                .map_or(depth, |(distance, _)| distance)
        };
        exit(side).min(exit(-side))
    }
}

#[test]
fn the_rail_coping_is_not_the_floor_under_a_boot() {
    // The test wall starts 79 cm ahead. A thin stone cap projects 6 cm
    // towards the walker, leaving air underneath it.
    let mut faces = climb::obstacle(1.25, 1., 0.);
    faces.push([
        Vec3::new(-1., 1.25, -0.73),
        Vec3::new(1., 1.25, -0.73),
        Vec3::new(0., 1.25, -0.90),
    ]);
    let stone = climb::stone(&faces);
    let rules = WalkRules::in_metres();
    let probe = SkinProbe::new(&stone, Vec3::ZERO, Vec3::NEG_Z, &rules);
    let depth = |y| probe.depth_in_stone(&stone, Vec3::new(0., y, -0.76));
    assert_eq!(depth(0.12), 0., "open air under the coping");
    assert!(
        (depth(-0.05) - 0.05).abs() < 0.0001,
        "boot sunk 5 cm into the paving"
    );
    // The paving ends a centimetre before a low kerb. A toe over that crack is
    // not under the kerb's top.
    let mut kerb = climb::obstacle(0.2, 1., 0.);
    for corner in kerb.iter_mut().flatten() {
        if corner.y == 0. && corner.z > -0.795 {
            corner.z += 0.01;
        }
    }
    let kerb = climb::stone(&kerb);
    let over_the_crack = Vec3::new(0., 0.05, -0.786);
    assert!(probe.depth_in_stone(&kerb, over_the_crack) <= 0.02);
    // A real face still counts, even when the point is far below the top.
    let inside = probe.depth_in_stone(&stone, Vec3::new(0., 0.12, -0.84));
    assert!((0.049..0.053).contains(&inside), "{inside}");
}

#[test]
fn a_boot_on_the_tread_below_a_handrail_is_not_in_the_stone() {
    let flight = climb::below_chest::low_obstacles()
        .into_iter()
        .find(|low| low.name.contains("rises 0.31"))
        .expect("the handrail of a flight");
    let rules = WalkRules::in_metres();
    let probe = SkinProbe::new(&flight.stone, Vec3::ZERO, Vec3::NEG_Z, &rules);
    let depth = |x, y| probe.depth_in_stone(&flight.stone, Vec3::new(x, y, -0.855));
    let touches = depth(0.2524, 0.1555);
    assert!(touches < 0.003, "on the tread at 0.155 m: {touches}");
    let sunk = depth(0.4, 0.105);
    assert!((sunk - 0.05).abs() < 0.001, "5 cm in that tread: {sunk}");
}

#[test]
fn the_higher_tread_beside_a_boot_does_not_count_as_ground_under_it() {
    // Look along the stair, with the riser on the left. The edge is
    // just within the 5 mm ball used to bridge a crack in the floor.
    let faces = climb::obstacle(0.055, 1., 0.)
        .into_iter()
        .map(|face| face.map(|p| Vec3::new(p.z, p.y, -p.x)))
        .collect::<Vec<_>>();
    let stone = climb::stone(&faces);
    let rules = WalkRules::in_metres();
    let probe = SkinProbe::new(&stone, Vec3::ZERO, Vec3::NEG_Z, &rules);
    let depth = |side: f32, y| {
        let point = Vec3::new(-0.79 + side, y, 0.);
        probe.depth_in_stone(&stone, point)
    };
    assert_eq!(depth(0.0049, 0.008), 0., "in air beside the higher tread");
    assert!(
        (depth(-0.0049, 0.008) - 0.0049).abs() < 0.0001,
        "inside the higher tread, close to the side"
    );
    assert!(
        (depth(0.0049, -0.05) - 0.05).abs() < 0.0001,
        "inside the lower tread"
    );
}

#[test]
fn the_depth_at_a_riser_uses_either_side_without_hiding_a_sunk_boot() {
    let rules = WalkRules::in_metres();
    // A 10 cm high, 10 cm wide step. Approach along the step, then
    // turn round. The near and far sides must give the same reading.
    let stone = climb::stone(&climb::obstacle(0.10, 0.10, 0.));
    for ahead in [Vec3::X, Vec3::NEG_X] {
        let probe = SkinProbe::new(&stone, Vec3::ZERO, ahead, &rules);
        for inside in [0.00003, 0.0036, 0.05] {
            for z in [-0.79 - inside, -0.89 + inside] {
                let p = Vec3::new(0., 0.05, z);
                let measured = probe.depth_in_stone(&stone, p);
                assert!(
                    (measured - inside).abs() < 0.00002,
                    "{p} facing {ahead}: {measured} m, expected {inside} m"
                );
            }
        }
    }
}

fn feet_under(stone: &Stone, focus: Vec3, rules: &WalkRules) -> Vec3 {
    let (ground, _) = stone
        .floor(focus, 0., rules.scale.metres(3.))
        .expect("ground under the focus");
    stone
        .step(
            focus.with_y(ground),
            Vec2::ZERO,
            rules.body(),
            rules.limits(),
        )
        .feet
}

fn installed_ground() -> Ground {
    let cells = PathBuf::from(std::env::var_os("AETHERFALL_WALK_CELLS").unwrap());
    block_on(Ground::open(cells, CityPins::installed(), ROOT)).unwrap()
}

fn installed_stone(around: Vec3) -> Stone {
    let mut ground = installed_ground();
    hold(&mut ground, around);
    Stone::City(ground)
}

/// Waits until every cell within 6 city units of `around` is read.
fn hold(ground: &mut Ground, around: Vec3) {
    let start = Instant::now();
    while !ground.is_held_at(&[
        around,
        around + Vec3::Z * 6.,
        around - Vec3::Z * 6.,
        around + Vec3::X * 6.,
        around - Vec3::X * 6.,
    ]) {
        assert!(start.elapsed().as_secs() < 30, "no stone at {around}");
        ground.hold_around(around, Vec2::X);
        std::thread::yield_now();
    }
}

/// Distances to the first stone at five heights, and the top of the stone
/// every 10 cm on the way, all in metres from the feet.
fn print_the_stone_ahead(stone: &Stone, feet: Vec3, yaw: f32, rules: &WalkRules) {
    let m = |v| rules.scale.metres(v);
    let along = direction_of(yaw).extend(0.).xzy();
    let faces = [0.3, 0.75, 1.2, 1.7, 2.2].map(|height| {
        let from = feet + Vec3::Y * m(height);
        let way = stone.ball_way(from, from + along * m(2.), m(0.012));
        (height, (way < 1.).then_some((way * 200.).round() / 100.))
    });
    let tops = (1..=16_u8)
        .map(|step| {
            let at = feet + along * m(f32::from(step) * 0.1);
            stone
                .floor(at.with_y(feet.y + m(3.)), 0., m(4.))
                .map(|(y, normal)| {
                    let above = (rules.scale.real(y - feet.y) * 100.).round() / 100.;
                    (above, (normal.y * 100.).round() / 100.)
                })
        })
        .collect::<Vec<_>>();
    println!("AHEAD yaw {:.0}: faces {faces:?}", yaw.to_degrees());
    println!("AHEAD yaw {:.0}: tops {tops:?}", yaw.to_degrees());
}

/// The first refusal of each kind, and how many there were of it.
fn counted(notes: Vec<ClimbRefusal>) -> Vec<(ClimbRefusal, u32)> {
    let mut kinds: Vec<(ClimbRefusal, u32)> = Vec::new();
    for note in notes {
        match kinds
            .iter_mut()
            .find(|(kind, _)| discriminant(kind) == discriminant(&note))
        {
            Some((_, count)) => *count += 1,
            None => kinds.push((note, 1)),
        }
    }
    kinds
}

/// Ninety frames of the keys. Prints each kind of refusal once, with the
/// value it had first and how often it came.
fn try_keys(mut walker: Walker, keys: Keys, stone: &Stone, rules: &WalkRules) -> Tried {
    take_refusals();
    let yaw = walker.facing;
    let mut climbed = false;
    for frame in 0..90 {
        let steering = keys.at(frame);
        walker.follow_keys(steering, yaw, stone, rules);
        let way = walker.pace(steering, yaw, ANY_VELOCITY, rules, FRAME_S);
        walker.step(stone, way, rules, FRAME_S);
        climbed = matches!(walker.posture, Posture::Climbing(_));
        if climbed {
            break;
        }
    }
    let kinds = counted(take_refusals());
    println!(
        "TRY yaw {:.0} {keys:?}: climbed {climbed}, refused {kinds:?}",
        yaw.to_degrees()
    );
    Tried {
        climbed,
        refused: kinds,
    }
}
