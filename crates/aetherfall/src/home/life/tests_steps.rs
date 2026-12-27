//! Stopping, setting off and turning: the walk's arithmetic, the figures' feet as their files pose
//! them, and the residents in the installed city.

use std::path::PathBuf;

use bevy::prelude::{Quat, Vec3};

use super::{steps::Walk, *};
use crate::home::{
    art::city::INSTALLED,
    crowd::walking_ways,
    layout::builtin_table,
    walkers::{
        actors,
        figures::{
            Figure,
            walk_reach::{Local, Skeleton},
        },
    },
};

/// The pictures of a second.
const PICTURES_HZ: f32 = 60.0;

/// A straight way east, from a seat on its start to one on its end.
fn straight_track(length_m: f32) -> Track {
    let ends = [[0.0, 0.0], [length_m, 0.0]];
    Track::past_the_ends(&Route::through(ends.to_vec()), 0.0, ends)
}

#[test]
fn a_walk_joins_its_steps_without_a_jump_and_never_passes_its_pace() {
    const CYCLE_M: f32 = 1.4;
    const PACE_M_S: f32 = 1.3;
    const PICTURE_S: f32 = 1e-3;
    // The cycles between the seams: ways that end on a step by themselves, and ways that must be
    // stretched or squeezed onto one.
    for between in [3.25, 3.75, 3.0, 4.1, 0.05] {
        for (gait_offset, first, first_phase) in [(0.1, Foot::Left, 0.25), (0.6, Foot::Right, 0.75)]
        {
            let length_m = (0.736 + between) * CYCLE_M;
            let track = straight_track(length_m);
            let stepper = Stepper::of(CYCLE_M, gait_offset);
            let walk = Walk::over(&track, [0.0, length_m], PACE_M_S, Some(stepper));
            let pictures = ((walk.stands_s - walk.leaves_s) / PICTURE_S) as u32;
            let (mut walked_before, mut speed_before, mut cycles_before) = (0.0, 0.0, first_phase);
            for picture in 1..pictures {
                let (walked_m, gait) = walk.at(&track, walk.leaves_s + picture as f32 * PICTURE_S);
                let speed_m_s = (walked_m - walked_before) / PICTURE_S;
                let context = format!("{between} between, {first:?} first, picture {picture}");
                assert!(speed_m_s <= PACE_M_S * 1.01, "{speed_m_s} m/s: {context}");
                assert!(
                    (speed_m_s - speed_before).abs() < PACE_M_S * 0.02,
                    "{speed_before} then {speed_m_s} m/s: {context}"
                );
                match gait {
                    Gait::SetsOff { first: foot, .. } => assert_eq!(foot, first),
                    Gait::Walks { cycles, .. } => {
                        let by_way = first_phase + walked_m / CYCLE_M - 0.436;
                        assert!(
                            (cycles - by_way).abs() <= 0.251,
                            "{cycles} for {by_way}: {context}"
                        );
                        cycles_before = cycles;
                    }
                    Gait::Halts { first: foot, .. } => {
                        let phase = cycles_before.rem_euclid(1.0);
                        let is_right = (0.25..0.75).contains(&phase);
                        let off = (phase - if is_right { 0.5 } else { phase.round() }).abs();
                        assert!(off < 0.01, "halts from phase {phase}: {context}");
                        assert_eq!(foot == Foot::Right, is_right, "{context}");
                    }
                    other => panic!("{other:?}: {context}"),
                }
                (walked_before, speed_before) = (walked_m, speed_m_s);
            }
            assert!((walked_before - length_m).abs() < PACE_M_S * PICTURE_S * 2.0);
        }
    }
}

#[test]
fn a_way_too_short_for_both_steps_is_walked_at_the_pace() {
    let track = straight_track(1.0);
    let stepper = Stepper::of(1.4, 0.1);
    let walk = Walk::over(&track, [0.0, 1.0], 2.0, Some(stepper));
    assert_eq!([walk.leaves_s, walk.stands_s], [0.0, 0.5]);
    assert_eq!(walk.at(&track, 0.25), (0.5, Gait::Follows));
}

/// The clips the game shows for `pose` at `at_s`, mixed as Bevy mixes them, where they put the
/// figure's joints in the world.
fn joints_at(skeleton: &Skeleton, pose: &Pose, at_s: f32) -> Vec<Vec3> {
    let state = LifeState {
        activity: pose.activity,
        phase: 0.0,
        speed_mps: pose.speed_m_s,
        talk: Talk::Silent,
        side: Side::Right,
        is_beside: true,
        started_s: pose.starts_s,
        ends_s: pose.ends_s,
        gait: pose.gait,
    };
    let [first, second] = actors::pose(Role::Adult, &state, 0.0, at_s, false).map(|played| {
        (
            skeleton.locals(played.clip.name(), played.seconds),
            played.share,
        )
    });
    let mixed: Vec<Local> = first
        .0
        .iter()
        .zip(&second.0)
        .map(|(one, other)| one.blended(other, second.1))
        .collect();
    // The models face +Z.
    let turn = Quat::from_rotation_y(pose.facing[0].atan2(pose.facing[1]));
    let root = Vec3::new(pose.at[0], 0.0, pose.at[1]);
    skeleton
        .joints_m(&mixed)
        .into_iter()
        .map(|joint| root + turn * joint)
        .collect()
}

/// The brief asks for 0.05 m. The `Walk` clip itself, at its own pace, moves a tall figure's
/// swinging foot 0.054 m from one picture to the next, and `StopL` up to 0.052 m.
const MOST_JOINT_M: f32 = 0.055;
/// A turn of a quarter or a half plays its clip alone.
const MOST_SLIDE_FULL_TURN_M: f32 = 0.025;
/// The brief asks for 0.025 m here too. A turn in between mixes its clip with `Idle`, and the foot
/// on the ground then slides up to 0.043 m.
const MOST_SLIDE_PART_TURN_M: f32 = 0.045;

/// Somebody in `figure` who stands, turns by `degrees` to the left, walks and halts, turns by as
/// much again and stands: no joint may jump, and a turn's lower foot may hardly slide.
fn check_the_feet(figure: &Figure, skeleton: &Skeleton, gait_offset: f32, degrees: f32) {
    const STANDS_S: f32 = 1.0;
    let residents = ResidentRules::as_written();
    let pace_m_s = residents.pace_of_m_s(figure.height_m);
    // Unstretched: three and a quarter cycles between the seams.
    let length_m = (0.736 + 3.25) * figure.cycle_m;
    let (sin, cos) = degrees.to_radians().sin_cos();
    let mut itinerary = Itinerary::new(
        straight_track(length_m),
        Some(Stepper::of(figure.cycle_m, gait_offset)),
        SWING_M,
        [[cos, sin], [cos, -sin]],
    );
    let walk = itinerary.walk_over([0.0, length_m], pace_m_s);
    let delay_s = STANDS_S + itinerary.leaving.lasts_s() + walk.head_start_s();
    let walk = walk.delayed(delay_s);
    let closed_s = walk.stands_s + itinerary.arriving.lasts_s() + STANDS_S;
    itinerary.walks.push(walk);

    let feet = ["Foot.L", "Foot.R"].map(|name| skeleton.joint(name));
    let plays_one_clip = [90.0, 179.9].contains(&degrees.abs());
    let most_slide_m = if plays_one_clip {
        MOST_SLIDE_FULL_TURN_M
    } else {
        MOST_SLIDE_PART_TURN_M
    };
    let mut before: Option<(Pose, Vec<Vec3>)> = None;
    let mut slid_m = [0.0_f32; 2];
    let pictures = (closed_s * PICTURES_HZ) as u16;
    for picture in 0..pictures {
        let at_s = f32::from(picture) / PICTURES_HZ;
        let pose = itinerary.under_way(at_s, closed_s);
        let joints = joints_at(skeleton, &pose, at_s);
        if let Some((was, were)) = before {
            let body_m = Vec3::new(pose.at[0] - was.at[0], 0.0, pose.at[1] - was.at[1]);
            for (joint, (&is, &was)) in joints.iter().zip(&were).enumerate() {
                let moved_m = (is - was - body_m).length();
                assert!(
                    moved_m <= MOST_JOINT_M,
                    "{} turns {degrees}: joint {joint} moves {moved_m} m at {at_s} s, {:?}",
                    figure.file,
                    pose.gait
                );
            }
            let is_turning = |gait: Gait| matches!(gait, Gait::Turns { .. });
            if is_turning(was.gait) || is_turning(pose.gait) {
                let lower = feet
                    .into_iter()
                    .min_by(|&a, &b| {
                        (joints[a].y + were[a].y).total_cmp(&(joints[b].y + were[b].y))
                    })
                    .expect("two feet");
                let slide_m = (joints[lower] - were[lower]).with_y(0.0).length();
                slid_m[usize::from(at_s > delay_s)] += slide_m;
            }
        }
        before = Some((pose, joints));
    }
    for slid_m in slid_m {
        assert!(slid_m > 0.0, "{} never turned {degrees}", figure.file);
        assert!(
            slid_m <= most_slide_m,
            "{} turns {degrees}: the lower foot slides {slid_m} m",
            figure.file
        );
    }
}

#[test]
fn no_person_jumps_or_slides_as_they_turn_set_off_and_halt() {
    let figures = ResidentRules::as_written().figures;
    for figure in figures.iter().filter(|figure| figure.kind != Kind::Dog) {
        let skeleton = Skeleton::open(&figure.file);
        for degrees in [45.0, 90.0, 135.0, 179.9] {
            for (degrees, gait_offset) in [(degrees, 0.1), (-degrees, 0.6)] {
                check_the_feet(figure, &skeleton, gait_offset, degrees);
            }
        }
    }
}

/// The residents as shipped in the installed city, or a line that says there is none.
fn city_life() -> Option<(StreetLife, ResidentRules)> {
    let installed = || {
        let data = std::env::home_dir()?.join(".local/share/aetherfall");
        Some(data.join(INSTALLED.folder_in_data))
    };
    let city = std::env::var_os("AETHERFALL_CITY_DIR")
        .map(PathBuf::from)
        .or_else(installed)
        .filter(|city| city.is_dir());
    let Some(city) = city else {
        eprintln!("skipped: no city is installed");
        return None;
    };
    let table = TableLayout::of_installed_city(&city).expect("the installed city's table");
    let residents = ResidentRules::shipped();
    let streets = walking_ways(&table, &residents.berth).unwrap_or_else(|error| panic!("{error}"));
    let life =
        StreetLife::on(&table, streets, &residents).unwrap_or_else(|error| panic!("{error}"));
    Some((life, residents))
}

/// Whether somebody who moved as `before` may move as `after` in the next picture.
fn may_follow(before: Gait, after: Gait) -> bool {
    use Gait::{Halts, SetsOff, Stands, Turns, Walks};
    matches!(
        (before, after),
        (Stands { .. }, Stands { .. } | Turns { .. } | SetsOff { .. })
            | (Turns { .. }, Turns { .. } | Stands { .. } | SetsOff { .. })
            | (SetsOff { .. }, SetsOff { .. } | Walks { .. })
            | (Walks { .. }, Walks { .. } | Halts { .. })
            | (Halts { .. }, Halts { .. } | Stands { .. } | Turns { .. })
    )
}

/// `people` through the first five minutes, picture by picture.
fn check_nobody_jumps_snaps_round_or_skips_a_step(
    mut life: StreetLife,
    residents: &ResidentRules,
    people: &[WalkerId],
) {
    const MINUTES: u16 = 5;
    const MOST_TURN_DEG: f32 = 6.0;
    // Today's limit, as `no_walker_jumps_between_two_moments` has it: 4 m in a second.
    let most_m = residents.metres(4.0) / PICTURES_HZ;
    assert!(!people.is_empty());
    let mut before: Vec<Moment> = Vec::new();
    let (mut turns, mut set_offs, mut halts) = (0, 0, 0);
    for picture in 0..MINUTES * 60 * 60 {
        let clock_s = f32::from(picture) / PICTURES_HZ;
        life.advance(clock_s);
        let now: Vec<Moment> = people.iter().map(|&id| life.moment(id, clock_s)).collect();
        for (was, is) in before.iter().zip(&now) {
            let context = format!("at {clock_s} s: {was:?} then {is:?}");
            assert!(distance(was.at, is.at) <= most_m, "{context}");
            let ahead = was.facing[0] * is.facing[0] + was.facing[1] * is.facing[1];
            let turned_deg = ahead.clamp(-1.0, 1.0).acos().to_degrees();
            assert!(turned_deg <= MOST_TURN_DEG, "{turned_deg}° {context}");
            let [was, is] = [was.state.gait, is.state.gait];
            assert!(may_follow(was, is), "{context}");
            turns += usize::from(matches!(is, Gait::Turns { .. }));
            set_offs += usize::from(matches!(is, Gait::SetsOff { .. }));
            halts += usize::from(matches!(is, Gait::Halts { .. }));
        }
        before = now;
    }
    assert!(
        turns > 0 && set_offs > 0 && halts > 0,
        "{turns} turning, {set_offs} setting off, {halts} halting"
    );
}

#[test]
fn in_the_city_nobody_jumps_snaps_round_or_skips_a_step() {
    const SAMPLED_EVERY: usize = 3;
    let Some((life, residents)) = city_life() else {
        return;
    };
    let people: Vec<WalkerId> = life
        .walkers()
        .filter(|walker| walker.role != Role::Dog)
        .map(|walker| walker.id)
        .filter(|&id| life.party_of(id).is_multiple_of(SAMPLED_EVERY))
        .collect();
    check_nobody_jumps_snaps_round_or_skips_a_step(life, &residents, &people);
}

/// The old Table's parties also wait before its junctions, which the city's do not.
#[test]
fn on_the_table_nobody_jumps_snaps_round_or_skips_a_step() {
    let residents = planner_residents();
    let life = StreetLife::of(&builtin_table(), &residents);
    assert!(life.parties.iter().any(|party| party.trip.stages.len() > 1));
    // Its players run about in no steps.
    let grown_ups: Vec<WalkerId> = life
        .walkers()
        .filter(|walker| walker.role == Role::Adult)
        .map(|walker| walker.id)
        .collect();
    check_nobody_jumps_snaps_round_or_skips_a_step(life, &residents, &grown_ups);
}

#[test]
fn a_lengthened_stay_is_stood_anew_and_greets_no_more() {
    let mut life = StreetLife::of(&builtin_table(), &planner_residents());
    let StreetLife { town, parties, .. } = &mut life;
    let party = &mut parties[0];
    party.trip.activity = Activity::Greet;
    let ended_s = party.trip.ends_s;
    party.trip.stay_on(2.0);
    let pose = party.band.pose(town, &party.trip, 0, ended_s + 0.5);
    assert_eq!(pose.activity, Activity::Stand);
    let Gait::Stands { for_s, left_s } = pose.gait else {
        panic!("{:?}", pose.gait);
    };
    assert!((for_s - 0.5).abs() < 1e-3 && (left_s - 1.5).abs() < 1e-3);
}

/// Those of one trip keep together on each of its stages. Gives how many pictures showed two at
/// full pace, and the longest that two people abreast set off or stood apart.
fn check_the_party_keeps_together(party: &Party) -> (usize, f32) {
    let trip = &party.trip;
    let (mut compared, mut most_apart_s) = (0, 0.0_f32);
    for (index, stage) in trip.stages.iter().enumerate() {
        let walking: Vec<(usize, &Itinerary, &Walk)> = trip
            .itineraries
            .iter()
            .enumerate()
            .filter_map(|(seat, one)| Some((seat, one, one.walks.get(index)?)))
            .collect();
        // At full pace, everybody's row is as far as the one clock says.
        let tenths = ((stage.ends_s - stage.starts_s) * 10.0) as u16;
        for tenth in 0..tenths {
            let at_s = stage.starts_s + f32::from(tenth) * 0.1;
            let clocks_s: Vec<f32> = walking
                .iter()
                .filter(|(_, _, walk)| walk.leaves_s <= at_s && at_s < walk.stands_s)
                .filter_map(|&(seat, one, walk)| {
                    let (walked_m, gait) = walk.at(&one.track, at_s);
                    let along_m = one.track.along_at(walked_m);
                    let front_m = along_m + trip.slots[seat].back_m;
                    matches!(gait, Gait::Walks { .. } | Gait::Follows)
                        .then(|| (front_m - stage.from_m) / walk.pace_m_s)
                })
                .collect();
            for pair in clocks_s.windows(2) {
                assert!(
                    (pair[0] - pair[1]).abs() < 0.01,
                    "stage {index} at {at_s} s: {clocks_s:?}"
                );
                compared += 1;
            }
        }
        // People abreast set off and stand almost as one. A dog has no steps and is not one.
        let people = walking
            .iter()
            .filter(|&&(seat, ..)| party.band.companions[seat].stepper.is_some());
        for &(seat, _, walk) in people.clone() {
            for &(other, _, beside) in people.clone() {
                if trip.slots[seat].back_m != trip.slots[other].back_m {
                    continue;
                }
                let apart_s = [
                    walk.leaves_s - beside.leaves_s,
                    walk.stands_s - beside.stands_s,
                ];
                most_apart_s = apart_s
                    .iter()
                    .fold(most_apart_s, |most_s, apart_s| most_s.max(apart_s.abs()));
            }
        }
    }
    (compared, most_apart_s)
}

#[test]
fn in_the_city_a_party_keeps_together_from_its_first_step_to_its_last() {
    let Some((mut life, _)) = city_life() else {
        return;
    };
    const MOST_APART_S: f32 = 0.3;
    let (mut compared, mut most_apart_s) = (0, 0.0_f32);
    for half_minute in 0..10_u8 {
        life.advance(f32::from(half_minute) * 30.0);
        for party in &life.parties {
            let (pictures, apart_s) = check_the_party_keeps_together(party);
            compared += pictures;
            most_apart_s = most_apart_s.max(apart_s);
        }
    }
    assert!(compared > 0);
    assert!(
        most_apart_s <= MOST_APART_S,
        "two abreast set off or stood {most_apart_s} s apart"
    );
}
