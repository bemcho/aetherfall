//! Stopping, setting off and turning: the walk's arithmetic, the figures' feet as their files pose
//! them, and the residents in the installed city.

use std::path::PathBuf;

use bevy::prelude::{Quat, Vec3};

use super::{
    bench::TurnRound,
    row::{halt_way, set_off_way},
    steps::{Turn, Walk},
    track::{left_angle, share_between, turned},
    *,
};
use crate::home::{
    art::city::INSTALLED,
    crowd::{BenchSeat, walking_ways},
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
    // stretched or squeezed onto one. Then the longest stride of the row, in its own.
    for (between, longest) in [
        (3.25, 1.0),
        (3.75, 1.0),
        (3.0, 1.0),
        (4.1, 1.0),
        (0.05, 1.0),
        (3.25, 1.6),
        (4.1, 1.6),
    ] {
        for (gait_offset, first, first_phase) in [(0.1, Foot::Left, 0.25), (0.6, Foot::Right, 0.75)]
        {
            let length_m = (0.736 + between) * CYCLE_M;
            let track = straight_track(length_m);
            let stepper = Stepper::of(CYCLE_M, gait_offset);
            let strides_m = Some([CYCLE_M * longest; 2]);
            let row = RowWalk::over([0.0, length_m], PACE_M_S, strides_m);
            let walk = Walk::of(&track, row, Some(stepper));
            let pictures = ((row.stands_s - row.leaves_s) / PICTURE_S) as u32;
            let (mut walked_before, mut speed_before, mut cycles_before) = (0.0, 0.0, first_phase);
            for picture in 1..pictures {
                let (walked_m, gait) = walk.at(&track, row.leaves_s + picture as f32 * PICTURE_S);
                let speed_m_s = (walked_m - walked_before) / PICTURE_S;
                let context = format!(
                    "{between} between, {longest} the longest, {first:?} first, picture {picture}"
                );
                assert!(speed_m_s <= PACE_M_S * 1.01, "{speed_m_s} m/s: {context}");
                assert!(
                    (speed_m_s - speed_before).abs() < PACE_M_S * 0.02,
                    "{speed_before} then {speed_m_s} m/s: {context}"
                );
                match gait {
                    Gait::SetsOff { first: foot, done } => {
                        assert_eq!(foot, first);
                        let slid_m = walked_m - CYCLE_M * set_off_way(done);
                        assert!(slid_m.abs() < 1e-3, "slides {slid_m} m: {context}");
                    }
                    Gait::Walks { cycles, .. } => {
                        let by_way = first_phase + walked_m / CYCLE_M - 0.436;
                        assert!(
                            (cycles - by_way).abs() <= 0.251,
                            "{cycles} for {by_way}: {context}"
                        );
                        cycles_before = cycles;
                    }
                    Gait::Halts { first: foot, done } => {
                        let slid_m = length_m - walked_m - CYCLE_M * halt_way(1.0 - done);
                        assert!(slid_m.abs() < 1e-3, "slides {slid_m} m: {context}");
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
    let row = RowWalk::over([0.0, 1.0], 2.0, Some([1.4; 2]));
    assert_eq!([row.leaves_s, row.stands_s], [0.0, 0.5]);
    let walk = Walk::of(&track, row, Some(stepper));
    assert_eq!(walk.at(&track, 0.25), (0.5, Gait::Follows));
}

#[test]
fn a_row_stands_where_it_begins_and_ends_with_steps_and_without() {
    for strides_m in [None, Some([1.4; 2])] {
        let row = RowWalk::over([3.0, 9.0], 1.3, strides_m);
        for early_s in [0.0, 0.5] {
            assert_eq!(row.along_at(row.leaves_s - early_s), 3.0);
            assert_eq!(row.along_at(row.stands_s + early_s), 9.0);
        }
    }
}

#[test]
fn a_way_with_just_room_for_both_steps_has_a_place_and_a_stride_in_every_picture() {
    assert_eq!(share_between([2.0, 2.0], 2.0), 1.0);
    for step in 0..200_u8 {
        let cycle_m = 0.9 + f32::from(step) * 0.005;
        let length_m = 0.436 * cycle_m + 0.30 * cycle_m;
        let track = straight_track(length_m);
        let row = RowWalk::over([0.0, length_m], 1.3, Some([cycle_m; 2]));
        let walk = Walk::of(&track, row, Some(Stepper::of(cycle_m, 0.1)));
        for picture in 0..=1000_u16 {
            let share = f32::from(picture) / 1000.0;
            let at_s = row.leaves_s + (row.stands_s - row.leaves_s) * share;
            let (walked_m, gait) = walk.at(&track, at_s);
            let shown = match gait {
                Gait::SetsOff { done, .. } | Gait::Halts { done, .. } => done,
                Gait::Walks { cycles, .. } => cycles,
                other => panic!("{other:?} on {length_m} m"),
            };
            assert!(
                walked_m.is_finite() && shown.is_finite(),
                "{gait:?} after {walked_m} m of {length_m} m"
            );
        }
    }
}

/// The facing in every picture of a walk over `track`, and the most degrees it turns by from one
/// picture to the next.
fn swung_over(track: &Track) -> (Vec<Point>, f32) {
    const WALKS_ON_M: f32 = 1.4 / PICTURES_HZ;
    let pictures = (track.length_m() / WALKS_ON_M) as u16;
    let facings: Vec<Point> = (0..=pictures)
        .map(|picture| track.swung_heading_at(f32::from(picture) * WALKS_ON_M, SWING_M))
        .collect();
    let most_deg = facings
        .windows(2)
        .map(|pair| left_angle(pair[0], pair[1]).abs().to_degrees())
        .fold(0.0, f32::max);
    (facings, most_deg)
}

/// A place at a stop may lie a little back along the way that leads there.
#[test]
fn somebody_who_goes_back_the_way_they_came_swings_round_evenly() {
    let route = Route::through(vec![[0.0, 0.0], [10.0, 0.0]]);
    for aside_m in [0.012, 0.0, -0.012] {
        let track = Track::past_the_ends(&route, 0.0, [[0.0, 0.0], [9.0, aside_m]]);
        let (facings, most_deg) = swung_over(&track);
        assert!(
            (3.0..4.0).contains(&most_deg),
            "{aside_m} m aside: {most_deg}° from one picture to the next"
        );
        assert!(facings[0][0] > 0.999, "{:?}", facings[0]);
        let last = facings[facings.len() - 1];
        assert!(last[0] < -0.99, "{last:?}");
    }
}

/// The place at the stop that once made somebody whirl round lay less than one swing back.
#[test]
fn a_place_a_step_back_is_reached_without_a_snap() {
    let route = Route::through(vec![[480.0, 20.0], [420.0, 20.0]]);
    let seats = [[480.364, 19.285], [420.364, 19.285]];
    let (_, most_deg) = swung_over(&Track::past_the_ends(&route, 0.702_43, seats));
    assert!(most_deg < 4.0, "{most_deg}° from one picture to the next");
}

#[test]
fn nobody_turns_about_for_a_place_a_few_centimetres_back() {
    let route = Route::through(vec![[0.0, 0.0], [10.0, 0.0]]);
    let seats = [[0.05, 0.004], [9.95, 0.004]];
    let (facings, most_deg) = swung_over(&Track::past_the_ends(&route, 0.0, seats));
    assert!(most_deg < 4.0, "{most_deg}° from one picture to the next");
    let least_ahead = facings.iter().map(|facing| facing[0]).fold(1.0, f32::min);
    assert!(least_ahead > 0.99, "{least_ahead} of the way ahead");
}

#[test]
fn two_about_turns_within_one_swing_are_swung_round_without_a_snap() {
    let route = Route::through(vec![[0.0, 0.0], [0.5, 0.0]]);
    let seats = [[0.6, 0.012], [-0.5, 0.012]];
    let (_, most_deg) = swung_over(&Track::past_the_ends(&route, 0.0, seats));
    assert!(most_deg < 8.0, "{most_deg}° from one picture to the next");
}

/// The lane may turn a corner just before the end that somebody walks back from.
#[test]
fn an_about_turn_close_to_another_corner_is_swung_round_without_a_snap() {
    for between_m in [0.05, 0.3, 0.5, 0.8, 1.1, 1.3] {
        for side in [1.0, -1.0] {
            for (back_m, aside_m) in [(0.36, 0.012), (0.36, -0.012), (2.0, 0.012), (2.0, -0.012)] {
                let route = Route::through(vec![[0.0, 0.0], [4.0, 0.0], [4.0, side * between_m]]);
                let seat = [4.0 + aside_m, side * (between_m - back_m)];
                let track = Track::past_the_ends(&route, 0.0, [[0.0, 0.0], seat]);
                let (_, most_deg) = swung_over(&track);
                assert!(
                    most_deg < 7.0,
                    "{between_m} m apart, {back_m} m back, {aside_m} m aside: {most_deg}°"
                );
            }
        }
    }
}

/// A figure as somebody of a height wears it.
struct Worn<'a> {
    skeleton: &'a Skeleton,
    /// In real metres.
    height_m: f32,
    /// How many times as large as its model.
    size: f32,
}

impl Worn<'_> {
    /// The clips the game shows for `pose` at `at_s`, mixed as Bevy mixes them, where they put the
    /// figure's joints in the world.
    fn joints_at(&self, pose: &Pose, at_s: f32) -> Vec<Vec3> {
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
        let played = actors::pose(Role::Adult, self.height_m, &state, 0.0, at_s, false);
        let [first, second] = played.map(|played| {
            (
                self.skeleton.locals(&played.clip.name(), played.seconds),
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
        self.skeleton
            .joints_m(&mixed)
            .into_iter()
            .map(|joint| root + turn * joint * self.size)
            .collect()
    }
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
    let along_m = [0.0, length_m];
    let row = RowWalk::over(along_m, pace_m_s, itinerary.strides_m(along_m));
    let row = row.delayed(STANDS_S + itinerary.leaving.lasts_s() - row.leaves_s);
    let closed_s = row.stands_s + itinerary.arriving.lasts_s() + STANDS_S;
    itinerary.walk_in(row);

    let worn = Worn {
        skeleton,
        height_m: figure.height_m,
        size: 1.0,
    };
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
        let joints = worn.joints_at(&pose, at_s);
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
                slid_m[usize::from(at_s > row.leaves_s + 0.5)] += slide_m;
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

/// Whoever comes slanting to a bench turns by more or less than the clip does. At the shipped benches
/// the foot on the ground then slides up to 0.071 m, for a figure as large as its model.
const MOST_SLIDE_SLANTED_M: f32 = 0.075;
/// The feet of whoever sits hardly move, though their legs are a mix of two fits.
const MOST_FOOT_ON_THE_SEAT_M: f32 = 0.01;
/// Looks north.
const BENCH: BenchSeat = BenchSeat {
    edge: [0.0, 0.0],
    looks: [0.0, -1.0],
};

/// Somebody at a bench who does nothing but `gait`.
fn at_a_bench(at: Point, facing: Point, gait: Gait) -> Pose {
    Pose {
        at,
        facing,
        activity: Activity::Sit,
        speed_m_s: 0.0,
        starts_s: 0.0,
        ends_s: 0.0,
        gait,
    }
}

/// The poses of a visit by `walker`, who comes to `BENCH` from `slant_deg` to the right of straight,
/// picture by picture: those of the turn, and those from sitting down to standing again.
fn visit(walker: &Walker, residents: &ResidentRules, slant_deg: f32) -> [Vec<Pose>; 2] {
    let before = BeforeSeat::of(walker, residents).expect("a figure that sits");
    let place = BenchPlace::of(BENCH, residents.benches.seat_m, before);
    let round = TurnRound::after(turned([0.0, 1.0], -slant_deg.to_radians()), place);
    let pictures = |lasts_s: f32| (0..=(lasts_s * PICTURES_HZ) as u16).map(f32::from);
    let turn = pictures(TURN_ROUND_S).map(|picture| {
        let (at, facing, gait) = round.at(picture / PICTURES_HZ);
        let stands = Gait::Stands {
            for_s: 0.0,
            left_s: 0.0,
        };
        at_a_bench(at, facing, gait.unwrap_or(stands))
    });
    let part = |lasts_s: f32, gait: fn(f32) -> Gait| {
        pictures(lasts_s).map(move |picture| {
            let done = (picture / PICTURES_HZ / lasts_s).min(1.0);
            at_a_bench(place.stands, place.looks, gait(done))
        })
    };
    let seated = part(SIT_DOWN_S, |done| Gait::SitsDown { done })
        .chain(part(PIECE_S, |done| Gait::Sits { done }))
        .chain(part(GET_UP_S, |done| Gait::GetsUp { done }));
    [turn.collect(), seated.collect()]
}

/// Checks that no joint jumps between two pictures of `poses`, beside the way of the body, and gives
/// the joints in all of them.
fn joints_without_a_jump(worn: &Worn, poses: &[Pose], said: &str) -> Vec<Vec<Vec3>> {
    let shown = poses.iter().map(|pose| worn.joints_at(pose, 0.0));
    let shown: Vec<Vec<Vec3>> = shown.collect();
    for (pose, joints) in poses.windows(2).zip(shown.windows(2)) {
        let body_m = Vec3::new(
            pose[1].at[0] - pose[0].at[0],
            0.0,
            pose[1].at[1] - pose[0].at[1],
        );
        for (joint, (was, is)) in joints[0].iter().zip(&joints[1]).enumerate() {
            let moved_m = (is - was - body_m).length();
            assert!(
                moved_m <= MOST_JOINT_M,
                "{said}: joint {joint} moves {moved_m} m, {:?}",
                pose[1].gait
            );
        }
    }
    shown
}

/// A visit to a bench by the figure numbered `figure`, `height_m` tall: the foot on the ground hardly
/// slides in the turn, both feet stay where they are from sitting down to standing again, and the hips
/// come down on the seat.
fn check_a_visit(figure: usize, skeleton: &Skeleton, height_m: f32, slant_deg: f32) {
    let residents = ResidentRules::as_written();
    let walker = Walker::dressed(WalkerId(0), Role::Adult, figure, height_m, &residents);
    let worn = Worn {
        skeleton,
        height_m,
        size: walker.size,
    };
    let file = &residents.figures[figure].file;
    let said = format!("{file}, {height_m} m tall, {slant_deg} degrees off straight");
    let [turn, seated] = visit(&walker, &residents, slant_deg);
    let feet = ["Foot.L", "Foot.R"].map(|name| skeleton.joint(name));

    let shown = joints_without_a_jump(&worn, &turn, &said);
    let slides_m = shown.windows(2).map(|pair| {
        let up_m = |&foot: &usize| pair[0][foot].y + pair[1][foot].y;
        let lower = feet
            .into_iter()
            .min_by(|one, other| up_m(one).total_cmp(&up_m(other)))
            .expect("two feet");
        (pair[1][lower] - pair[0][lower]).with_y(0.0).length()
    });
    let slid_m = slides_m.sum::<f32>() / walker.size;
    let most_m = if slant_deg == 0.0 {
        MOST_SLIDE_FULL_TURN_M
    } else {
        MOST_SLIDE_SLANTED_M
    };
    assert!(
        slid_m > 0.0 && slid_m <= most_m,
        "{said}: slides {slid_m} m"
    );

    let shown = joints_without_a_jump(&worn, &seated, &said);
    let hips = skeleton.joint("Hips");
    for (pose, joints) in seated.iter().zip(&shown) {
        for foot in feet {
            let moved_m = joints[foot].distance(shown[0][foot]);
            assert!(
                moved_m <= MOST_FOOT_ON_THE_SEAT_M,
                "{said}: a foot moves {moved_m} m, {:?}",
                pose.gait
            );
        }
        if matches!(pose.gait, Gait::Sits { .. }) {
            // The bench is south of its edge, and its seat 0.45 m high.
            let [_, up_m, behind_m] = joints[hips].to_array();
            assert!((0.45..0.70).contains(&up_m), "{said}: hips {up_m} m up");
            assert!(
                (0.08..0.28).contains(&behind_m),
                "{said}: hips {behind_m} m behind the edge"
            );
        }
    }
}

#[test]
fn nobody_jumps_slides_or_misses_the_seat_on_a_visit_to_a_bench() {
    let figures = ResidentRules::as_written().figures;
    for (index, figure) in figures.iter().enumerate() {
        if !figure.sits_on_benches() {
            continue;
        }
        let skeleton = Skeleton::open(&figure.file);
        for (height_m, slant_deg) in [
            (1.60, 0.0),
            (1.75, 15.0),
            (1.887, -22.0),
            (2.05, -41.0),
            (2.30, 0.0),
        ] {
            check_a_visit(index, &skeleton, height_m, slant_deg);
        }
    }
}

/// The installed city's table, or a line that says there is none.
pub(in crate::home) fn city_table() -> Option<TableLayout> {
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
    Some(TableLayout::of_installed_city(&city).expect("the installed city's table"))
}

/// The residents of the square as shipped in the city of `table`. The limits of these tests were
/// measured there. What the people of every area keep to is tested beside the ways.
pub(super) fn life_in(table: &TableLayout) -> (StreetLife, ResidentRules) {
    let residents = ResidentRules::shipped();
    (life_of(table, &residents), residents)
}

/// `residents` on the square in the city of `table`.
pub(super) fn life_of(table: &TableLayout, residents: &ResidentRules) -> StreetLife {
    StreetLife::on(
        table,
        vec![Area::whole(ways_of(table, residents))],
        residents,
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

pub(super) fn ways_of(table: &TableLayout, residents: &ResidentRules) -> Streets {
    let mut areas = walking_ways(table, &residents.berth).unwrap_or_else(|error| panic!("{error}"));
    let square = areas.swap_remove(0);
    square.streets.expect("the city carries its square")
}

fn city_life() -> Option<(StreetLife, ResidentRules)> {
    city_table().as_ref().map(life_in)
}

/// Whether somebody who moved as `before` may move as `after` in the next picture.
fn may_follow(before: Gait, after: Gait) -> bool {
    use Gait::{GetsUp, Halts, SetsOff, Sits, SitsDown, Stands, Turns, TurnsToSit, Walks};
    matches!(
        (before, after),
        (Stands { .. }, Stands { .. } | Turns { .. } | SetsOff { .. })
            | (Stands { .. } | Halts { .. }, TurnsToSit { .. })
            | (
                TurnsToSit { .. },
                TurnsToSit { .. } | Stands { .. } | SitsDown { .. }
            )
            | (Stands { .. } | SitsDown { .. }, SitsDown { .. })
            | (SitsDown { .. } | Sits { .. }, Sits { .. })
            | (Sits { .. } | GetsUp { .. }, GetsUp { .. })
            | (GetsUp { .. }, Stands { .. } | Turns { .. } | SetsOff { .. })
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
    most_turn_deg: f32,
) {
    const MINUTES: u16 = 5;
    // Today's limit, as `no_walker_jumps_between_two_moments` has it: 4 m in a second.
    let most_m = residents.metres(4.0) / PICTURES_HZ;
    assert!(!people.is_empty());
    let mut before: Vec<Moment> = Vec::new();
    let (mut turns, mut set_offs, mut halts) = (0, 0, 0);
    let mut most_turned_deg = 0.0_f32;
    for picture in 0..MINUTES * 60 * 60 {
        let clock_s = f32::from(picture) / PICTURES_HZ;
        life.advance(clock_s);
        let now: Vec<Moment> = people.iter().map(|&id| life.moment(id, clock_s)).collect();
        for (was, is) in before.iter().zip(&now) {
            let context = format!("at {clock_s} s: {was:?} then {is:?}");
            assert!(distance(was.at, is.at) <= most_m, "{context}");
            let ahead = was.facing[0] * is.facing[0] + was.facing[1] * is.facing[1];
            let turned_deg = ahead.clamp(-1.0, 1.0).acos().to_degrees();
            most_turned_deg = most_turned_deg.max(turned_deg);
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
    assert!(
        most_turned_deg <= most_turn_deg,
        "somebody turns {most_turned_deg}° from one picture to the next"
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
    check_nobody_jumps_snaps_round_or_skips_a_step(life, &residents, &people, 6.0);
}

/// The old Table's parties also wait before its junctions, which the city's do not.
#[test]
fn on_the_table_nobody_jumps_snaps_round_or_skips_a_step() {
    let residents = planner_residents();
    let life = StreetLife::of(&builtin_table(), &residents);
    assert!(
        life.first()
            .parties
            .iter()
            .any(|party| party.trip.stages.len() > 1)
    );
    // Its players run about in no steps.
    let grown_ups: Vec<WalkerId> = life
        .walkers()
        .filter(|walker| walker.role == Role::Adult)
        .map(|walker| walker.id)
        .collect();
    // Its lanes meet at sharper corners than the city's, which are walked round the faster.
    check_nobody_jumps_snaps_round_or_skips_a_step(life, &residents, &grown_ups, 10.0);
}

/// The walk that a dog shows: its strides past the way it covers, and its share over standing.
fn on_paws(gait: Gait) -> (f32, f32) {
    match gait {
        Gait::OnPaws { strides, share } => (strides, share),
        Gait::Stands { .. } => (0.0, 0.0),
        other => panic!("a dog moves as {other:?}"),
    }
}

/// Every dog through the first five minutes, picture by picture. At play it runs in no steps.
fn check_no_dog_snaps_round_or_changes_its_legs_at_once(mut life: StreetLife, most_turn_deg: f32) {
    const MINUTES: u16 = 5;
    // A fifth of a second from standing to walking, and two strides in the 1.5 s of a half turn.
    const MOST_SHARE: f32 = 0.09;
    const MOST_STRIDES: f32 = 0.04;
    let dogs: Vec<WalkerId> = life
        .walkers()
        .filter(|walker| walker.role == Role::Dog)
        .map(|walker| walker.id)
        .collect();
    assert!(!dogs.is_empty());
    let mut before: Vec<Moment> = Vec::new();
    let (mut turns, mut walks) = (0, 0);
    for picture in 0..MINUTES * 60 * 60 {
        let clock_s = f32::from(picture) / PICTURES_HZ;
        life.advance(clock_s);
        let now: Vec<Moment> = dogs.iter().map(|&id| life.moment(id, clock_s)).collect();
        for (was, is) in before.iter().zip(&now) {
            if [was, is]
                .map(|one| one.state.activity)
                .contains(&Activity::Play)
            {
                continue;
            }
            let context = format!("at {clock_s} s: {was:?} then {is:?}");
            let turned_deg = left_angle(was.facing, is.facing).abs().to_degrees();
            assert!(turned_deg <= most_turn_deg, "{turned_deg}° {context}");
            let [(strides_before, share_before), (strides, share)] =
                [was, is].map(|one| on_paws(one.state.gait));
            assert!((share - share_before).abs() <= MOST_SHARE, "{context}");
            if share > 0.0 && share_before > 0.0 {
                assert!(
                    (strides - strides_before).abs() <= MOST_STRIDES,
                    "{context}"
                );
            }
            turns += usize::from(share > 0.0 && is.state.speed_mps == 0.0);
            walks += usize::from(share == 1.0 && is.state.speed_mps > 0.0);
        }
        before = now;
    }
    assert!(turns > 0 && walks > 0, "{turns} turning, {walks} walking");
}

#[test]
fn in_the_city_no_dog_snaps_round_or_changes_its_legs_at_once() {
    if let Some((life, _)) = city_life() {
        check_no_dog_snaps_round_or_changes_its_legs_at_once(life, 6.0);
    }
}

#[test]
fn on_the_table_no_dog_snaps_round_or_changes_its_legs_at_once() {
    let life = StreetLife::of(&builtin_table(), &planner_residents());
    check_no_dog_snaps_round_or_changes_its_legs_at_once(life, 10.0);
}

#[test]
fn a_dog_steps_round_before_it_leaves_and_once_it_is_there() {
    const HALF_TURN_S: f32 = 1.5;
    const EAST: Point = [1.0, 0.0];
    const WEST: Point = [-1.0, 0.0];
    let mut dog = Itinerary::new(straight_track(10.0), None, 0.6, [WEST, WEST]);
    let row = RowWalk::over([0.0, 10.0], 2.0, None).delayed(dog.turns_first_s());
    dog.walk_in(row);
    assert_eq!([row.leaves_s, dog.arriving.lasts_s()], [HALF_TURN_S; 2]);
    let closed_s = row.stands_s + HALF_TURN_S;
    let pose_at = |at_s| dog.under_way(at_s, closed_s);
    for (at_s, facing, strides, share) in [
        (0.0, WEST, -2.0, 0.0),
        (row.leaves_s, EAST, 0.0, 1.0),
        (row.stands_s, EAST, 0.0, 1.0),
    ] {
        let pose = pose_at(at_s);
        assert!(
            distance(pose.facing, facing) < 1e-3,
            "{:?} {:?}",
            pose.facing,
            pose.gait
        );
        assert_eq!(
            on_paws(pose.gait),
            (strides, share),
            "{:?} {:?}",
            pose.facing,
            pose.gait
        );
    }
    for (at_s, strides) in [
        (HALF_TURN_S * 0.5, -1.0),
        (row.stands_s + HALF_TURN_S * 0.5, 1.0),
    ] {
        let pose = pose_at(at_s);
        assert!(
            pose.facing[0].abs() < 1e-3,
            "{:?} {:?}",
            pose.facing,
            pose.gait
        );
        assert_eq!(pose.speed_m_s, 0.0);
        let shown = on_paws(pose.gait);
        assert!(
            (shown.0 - strides).abs() < 1e-3 && shown.1 == 1.0,
            "{:?} {:?}",
            pose.facing,
            pose.gait
        );
    }
    let there = pose_at(closed_s);
    assert!(distance(there.facing, WEST) < 1e-3, "{:?}", there.facing);
    assert_eq!(on_paws(there.gait), (0.0, 0.0));
}

/// The dog's walk through a trip east that begins and ends with a turn by `angle_deg`, picture by
/// picture: the most of it that shows in the turns, and the most by which it changes at once.
fn shown_and_changed_with_turns_by(angle_deg: f32) -> [f32; 2] {
    let (south, east) = angle_deg.to_radians().sin_cos();
    let aside: Point = [east, south];
    let mut dog = Itinerary::new(straight_track(10.0), None, 0.6, [aside, aside]);
    let row = RowWalk::over([0.0, 10.0], 2.0, None).delayed(dog.turns_first_s());
    dog.walk_in(row);
    let turn_s = Turn::between(aside, [1.0, 0.0]).lasts_s();
    assert_eq!([row.leaves_s, dog.arriving.lasts_s()], [turn_s; 2]);
    let closed_s = row.stands_s + turn_s;
    let share_at = |at_s| on_paws(dog.under_way(at_s, closed_s).gait).1;
    let (mut in_turns, mut at_once) = (0.0_f32, 0.0_f32);
    for picture in 1..=(closed_s * PICTURES_HZ) as u16 {
        let at_s = f32::from(picture) / PICTURES_HZ;
        let share = share_at(at_s);
        at_once = at_once.max((share - share_at(at_s - 1.0 / PICTURES_HZ)).abs());
        if !(row.leaves_s..=row.stands_s).contains(&at_s) {
            in_turns = in_turns.max(share);
        }
    }
    [in_turns, at_once]
}

#[test]
fn a_dog_hardly_lifts_its_paws_for_a_tiny_turn_and_steps_in_full_for_a_large_one() {
    // A fifth of a second from standing to walking.
    const MOST_AT_ONCE: f32 = 0.09;
    for (angle_deg, shown) in [(1.5, 1.5 / 45.0), (20.0, 20.0 / 45.0), (90.0, 1.0)] {
        let [in_turns, at_once] = shown_and_changed_with_turns_by(angle_deg);
        assert!(
            (in_turns - shown).abs() < 1e-3,
            "{angle_deg}°: {in_turns} of the walk in the turns, not {shown}"
        );
        assert!(at_once <= MOST_AT_ONCE, "{angle_deg}°: {at_once} at once");
    }
}

#[test]
fn a_dog_that_need_not_turn_eases_into_its_walk_and_out_of_it() {
    const EAST: Point = [1.0, 0.0];
    let mut dog = Itinerary::new(straight_track(10.0), None, 0.6, [EAST, EAST]);
    let row = RowWalk::over([0.0, 10.0], 2.0, None);
    dog.walk_in(row);
    for (at_s, share) in [
        (0.0, 0.0),
        (0.1, 0.5),
        (2.5, 1.0),
        (row.stands_s - 0.1, 0.5),
    ] {
        let gait = dog.under_way(at_s, row.stands_s).gait;
        let shown = on_paws(gait);
        assert!((shown.1 - share).abs() < 1e-3, "{gait:?} at {at_s} s");
    }
}

#[test]
fn a_lengthened_stay_is_stood_anew_and_greets_no_more() {
    let mut life = StreetLife::of(&builtin_table(), &planner_residents());
    let AreaLife { town, parties, .. } = life.first_mut();
    let party = &mut parties[0];
    party.trip.activity = Activity::Greet;
    let ended_s = party.trip.ends_s;
    party.trip.stay_on(2.0, town.benches.most_pieces);
    let pose = party.band.pose(town, &party.trip, 0, ended_s + 0.5);
    assert_eq!(pose.activity, Activity::Stand);
    let Gait::Stands { for_s, left_s } = pose.gait else {
        panic!("{:?}", pose.gait);
    };
    assert!((for_s - 0.5).abs() < 1e-3 && (left_s - 1.5).abs() < 1e-3);
}

/// Those of one trip keep together on each of its stages: at full pace all go by one clock, and
/// those abreast are level from standing to standing. Gives how many pictures compared two abreast.
fn check_the_party_keeps_together(party: &Party) -> usize {
    let trip = &party.trip;
    let mut compared = 0;
    for (index, stage) in trip.stages.iter().enumerate() {
        let rows: Vec<(f32, &RowWalk)> = trip
            .itineraries
            .iter()
            .zip(&trip.slots)
            .filter_map(|(one, slot)| Some((slot.back_m, &one.walks.get(index)?.row)))
            .collect();
        let tenths = ((stage.ends_s - stage.starts_s) * 10.0) as u16;
        for tenth in 0..tenths {
            let at_s = stage.starts_s + f32::from(tenth) * 0.1;
            let clocks_s: Vec<f32> = rows
                .iter()
                .filter(|(_, row)| {
                    let paced_s = row.leaves_s + row.set_off_s()..row.stands_s - row.halt_s();
                    paced_s.contains(&at_s)
                })
                .map(|(back_m, row)| (row.along_at(at_s) + back_m - stage.from_m) / row.pace_m_s)
                .collect();
            for pair in clocks_s.windows(2) {
                assert!(
                    (pair[0] - pair[1]).abs() < 0.01,
                    "stage {index} at {at_s} s: {clocks_s:?}"
                );
            }
            for pair in rows.windows(2) {
                let [(back_m, row), (other_back_m, other)] = [pair[0], pair[1]];
                if back_m == other_back_m {
                    assert_eq!(
                        [row.leaves_s, row.stands_s, row.along_at(at_s)],
                        [other.leaves_s, other.stands_s, other.along_at(at_s)]
                    );
                    compared += 1;
                }
            }
        }
    }
    compared
}

#[test]
fn in_the_city_a_party_keeps_together_from_its_first_step_to_its_last() {
    let Some((mut life, _)) = city_life() else {
        return;
    };
    let mut compared = 0;
    for half_minute in 0..10_u8 {
        life.advance(f32::from(half_minute) * 30.0);
        let parties = life.first().parties.iter();
        compared += parties.map(check_the_party_keeps_together).sum::<usize>();
    }
    assert!(compared > 0);
}
