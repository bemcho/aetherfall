//! Visits to the benches of the installed city, with more of them than ship.

use super::{
    bench::{GET_UP_S, SIT_DOWN_S},
    tests_steps::{city_table, life_of},
    *,
};

/// More than the city will have, for the tests to see enough visits.
const MANY_VISITS_PM: u16 = 150;
const PICTURES_HZ: u16 = 30;
const PICTURE_S: f32 = 1.0 / PICTURES_HZ as f32;
/// How much of a clip may have passed in the first picture that shows it.
const FIRST_PICTURE: f32 = 1.01 * PICTURE_S;

pub(super) fn with_visits(visits_pm: u16) -> ResidentRules {
    let mut residents = ResidentRules::shipped();
    residents.benches.visits_pm = visits_pm;
    residents
}

pub(super) fn life_with_many_visits(table: &TableLayout) -> (StreetLife, ResidentRules) {
    let residents = with_visits(MANY_VISITS_PM);
    (life_of(table, &residents), residents)
}

fn is_of_a_visit(gait: Gait) -> bool {
    use Gait::{GetsUp, Sits, SitsDown, TurnsToSit};
    matches!(
        gait,
        TurnsToSit { .. } | SitsDown { .. } | Sits { .. } | GetsUp { .. }
    )
}

#[test]
fn without_visits_the_timetable_is_the_same_to_the_bit_as_without_benches() {
    let Some(table) = city_table() else {
        return;
    };
    let residents = with_visits(0);
    let mut with = life_of(&table, &residents);
    let benches = |life: &StreetLife| {
        let stops = life.first().town.streets.stops.iter();
        stops.filter(|stop| stop.is_before_a_bench()).count()
    };
    assert!(benches(&with) > 0);
    let mut streets = tests_steps::ways_of(&table, &residents);
    streets.stops.retain(|stop| !stop.is_before_a_bench());
    let mut without = StreetLife::on(&table, vec![Area::whole(streets)], &residents).unwrap();
    for half_second in 0..=1_200_u16 {
        let clock_s = f32::from(half_second) * 0.5;
        with.advance(clock_s);
        without.advance(clock_s);
        for walker in without.walkers() {
            let id = walker.id;
            assert_eq!(with.moment(id, clock_s), without.moment(id, clock_s));
        }
    }
}

/// Follows everybody for ten minutes: each part of a visit begins where its clip does and comes after
/// the right one, nobody moves or turns while they sit, and they sit in their own place.
#[test]
fn a_visit_goes_from_walking_up_to_walking_off_without_a_jump() {
    use Gait::{GetsUp, Sits, SitsDown, Stands, TurnsToSit};
    let Some(table) = city_table() else {
        return;
    };
    let (mut life, _) = life_with_many_visits(&table);
    let walkers: Vec<Walker> = life.walkers().cloned().collect();
    let mut before: Vec<Moment> = Vec::new();
    // How often each part of a visit began.
    let mut begins = [0_usize; 4];
    for picture in 0..600 * u32::from(PICTURES_HZ) {
        let clock_s = picture as f32 * PICTURE_S;
        life.advance(clock_s);
        let ids = walkers.iter().map(|walker| walker.id);
        let now: Vec<Moment> = ids.map(|id| life.moment(id, clock_s)).collect();
        for ((walker, was), is) in walkers.iter().zip(&before).zip(&now) {
            let said = || format!("{:?} at {clock_s}: {was:?} then {is:?}", walker.id);
            let begun = match (was.state.gait, is.state.gait) {
                (TurnsToSit { .. }, TurnsToSit { .. })
                | (SitsDown { .. }, SitsDown { .. })
                | (GetsUp { .. }, GetsUp { .. }) => None,
                (Sits { done: was_done }, Sits { done }) => {
                    let goes_on = done > was_done || done <= FIRST_PICTURE;
                    assert!(goes_on, "{}", said());
                    None
                }
                (from, TurnsToSit { done, .. }) => {
                    assert!(!is_of_a_visit(from), "{}", said());
                    Some((0, done * bench::TURN_ROUND_S))
                }
                (TurnsToSit { .. } | Stands { .. }, SitsDown { done }) => {
                    Some((1, done * SIT_DOWN_S))
                }
                (SitsDown { .. }, Sits { done }) => Some((2, done * PIECE_S)),
                (Sits { .. }, GetsUp { done }) => Some((3, done * GET_UP_S)),
                (GetsUp { .. }, after) => {
                    assert!(!is_of_a_visit(after), "{}", said());
                    None
                }
                (TurnsToSit { .. }, Stands { .. }) => None,
                (was, is) => {
                    assert!(!is_of_a_visit(was) && !is_of_a_visit(is), "{}", said());
                    None
                }
            };
            if let Some((part, passed_s)) = begun {
                assert!(passed_s <= FIRST_PICTURE, "{}", said());
                begins[part] += 1;
            }
            if matches!(is.state.gait, SitsDown { .. } | Sits { .. }) {
                assert_eq!(Some(is.at), life.before_its_bench(walker.id), "{}", said());
                assert_eq!(is.state.activity, Activity::Sit, "{}", said());
                assert_eq!(walker.role, Role::Adult, "{}", said());
            }
            if matches!(was.state.gait, SitsDown { .. } | Sits { .. }) {
                assert_eq!((was.at, was.facing), (is.at, is.facing), "{}", said());
            }
        }
        before = now;
    }
    println!("visits: turned, sat down, sat, got up {begins:?}");
    assert!(begins.iter().all(|&times| times > 0), "{begins:?}");
}

/// Everybody at every half second of ten minutes with many visits, and the party each belongs to.
/// None without a city.
fn half_seconds_with_many_visits() -> Option<impl Iterator<Item = Vec<(usize, Moment)>>> {
    let (mut life, _) = life_with_many_visits(&city_table()?);
    let ids: Vec<WalkerId> = life.walkers().map(|walker| walker.id).collect();
    let everybody_at = move |half_second: u16| -> Vec<(usize, Moment)> {
        let clock_s = f32::from(half_second) * 0.5;
        life.advance(clock_s);
        let everybody = ids.iter();
        let everybody = everybody.map(|&id| (life.party_of(id), life.moment(id, clock_s)));
        everybody.collect()
    };
    Some((0..1_200).map(everybody_at))
}

/// Only the clip to the left steps back to a seat. A bench whose way in slants so far that the way
/// round to the right is much shorter needs another one.
#[test]
fn everybody_turns_to_the_left_before_the_benches_of_the_city() {
    let Some(moments) = half_seconds_with_many_visits() else {
        return;
    };
    let mut turning = 0;
    for (_, moment) in moments.flatten() {
        if let Gait::TurnsToSit { angle, .. } = moment.state.gait {
            assert!(angle > 0.0, "{moment:?}");
            turning += 1;
        }
    }
    assert!(turning > 0);
}

#[test]
fn of_two_on_a_bench_each_is_on_the_side_of_the_other_that_they_talk_from() {
    let Some(moments) = half_seconds_with_many_visits() else {
        return;
    };
    let mut talking = 0;
    for now in moments {
        let sitting: Vec<&(usize, Moment)> = now
            .iter()
            .filter(|(_, moment)| matches!(moment.state.gait, Gait::Sits { .. }))
            .collect();
        for (party, one) in &sitting {
            let mut others = sitting.iter().filter(|(theirs, _)| theirs == party);
            let Some((_, other)) = others.find(|(_, other)| other.at != one.at) else {
                assert_eq!(one.state.talk, Talk::Silent, "alone: {one:?}");
                continue;
            };
            let [ahead_east, ahead_south] = one.facing;
            let [east, south] = [0, 1].map(|axis| other.at[axis] - one.at[axis]);
            let to_the_right = south * ahead_east - east * ahead_south;
            let sits_on = if to_the_right > 0.0 {
                Side::Left
            } else {
                Side::Right
            };
            assert_eq!(one.state.side, sits_on, "{one:?} beside {other:?}");
            let answers = match one.state.talk {
                Talk::Speaker => Talk::Listener,
                Talk::Listener => Talk::Speaker,
                Talk::Silent => Talk::Silent,
            };
            assert_eq!(other.state.talk, answers, "{one:?} beside {other:?}");
            talking += usize::from(one.state.talk == Talk::Speaker);
        }
    }
    assert!(talking > 0, "nobody said anything");
}

/// The number of a party that sits, once one does.
fn first_to_sit(life: &mut StreetLife) -> usize {
    for second in 0..1_200_u16 {
        let clock_s = f32::from(second);
        life.advance(clock_s);
        let sits = |party: &Party| {
            let sat_s = clock_s - party.trip.departs_s - party.trip.closed_s;
            party.trip.activity == Activity::Sit && sat_s > SIT_DOWN_S
        };
        if let Some(index) = life.first().parties.iter().position(sits) {
            return index;
        }
    }
    panic!("nobody sat down in twenty minutes");
}

#[test]
fn who_finds_no_free_way_sits_on_by_whole_pieces_then_gets_up_and_stands() {
    let Some(table) = city_table() else {
        return;
    };
    let (mut life, residents) = life_with_many_visits(&table);
    let most_pieces = residents.benches.most_pieces;
    let index = first_to_sit(&mut life);
    let trip = &mut life.first_mut().parties[index].trip;
    let pieces = |trip: &Trip| (trip.ends_s - trip.closed_s - SIT_DOWN_S) / PIECE_S;

    while trip.activity == Activity::Sit {
        let before = pieces(trip);
        trip.stay_on(WAIT_S, most_pieces);
        if trip.activity == Activity::Sit {
            assert!((pieces(trip) - before - 1.0).abs() < 1e-3);
            assert!(pieces(trip) < f32::from(most_pieces) + 1e-3);
        } else {
            assert!((before - f32::from(most_pieces)).abs() < 1e-3);
        }
    }

    let up_s = trip.departs_s + trip.stands_from_s;
    let over_s = trip.over_s();
    assert!((over_s - up_s - WAIT_S).abs() < 1e-3);
    let person = life
        .walkers()
        .find(|walker| life.party_of(walker.id) == index)
        .map(|walker| walker.id)
        .unwrap();
    let place = life.before_its_bench(person);
    let gait_at = |clock_s: f32| {
        let moment = life.moment(person, clock_s);
        assert_eq!(Some(moment.at), place);
        moment.state.gait
    };
    assert!(matches!(
        gait_at(up_s - GET_UP_S * 0.5),
        Gait::GetsUp { .. }
    ));
    assert!(matches!(gait_at(up_s + 0.1), Gait::Stands { .. }));

    // They are on their feet as they go, however long they still wait.
    let number = life.first().parties[index].trip.number;
    let mut clock_s = up_s;
    while life.first().parties[index].trip.number == number {
        clock_s += PICTURE_S;
        assert!(clock_s < up_s + 600.0, "they never left");
        life.advance(clock_s);
        let gait = life.moment(person, clock_s).state.gait;
        assert!(!is_of_a_visit(gait), "{gait:?} at {clock_s}");
    }
    let gait = life.moment(person, clock_s + GET_UP_S * 0.5).state.gait;
    assert!(!is_of_a_visit(gait), "{gait:?} after they left");
}
