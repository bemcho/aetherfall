//! Two courts of full width with a narrow way between them: who takes it goes in single file there
//! and in their own rows everywhere else.

use super::*;
use crate::home::walkers::life::tests_places::{Trips, trips_at_narrow_ways};

/// Where the narrow way meets the two courts, and how far it reaches to a side.
const COURTS_EAST: [i32; 2] = [-30, 30];
const NARROW_SOUTH: i32 = 110;
const NARROW_HALF_WIDTH: i32 = 3;
/// So near to the narrow way somebody in a court may already or still be in single file.
const CHANGES_WITHIN_M: f32 = 35.0;

/// The plan of the two courts with the narrow way between them.
fn courts(people: u16) -> Vec<AreaPlan> {
    let ([runs, between], half_width) = (runs_of_the_courts(), NARROW_HALF_WIDTH);
    let narrow_runs = format!("[(run: {between}, half_width: {half_width})]");
    plans(&[&format!(
        r#"(name: "two courts", people: {people}, runs: [{runs}], narrow_runs: {narrow_runs})"#
    )])
}

/// The same with the way between them as wide as they are.
fn courts_with_wide_ways_only(people: u16) -> Vec<AreaPlan> {
    let [runs, between] = runs_of_the_courts();
    plans(&[&format!(
        r#"(name: "two courts", people: {people}, runs: [{runs}, {between}])"#
    )])
}

/// The two courts, and the way between them.
fn runs_of_the_courts() -> [String; 2] {
    let [west, east] = COURTS_EAST;
    [
        format!("(({west}, 45), ({west}, 175)), (({east}, 45), ({east}, 175))"),
        format!("(({west}, {NARROW_SOUTH}), ({east}, {NARROW_SOUTH}))"),
    ]
}

/// The builtin table over a map that between the courts has ground for a narrow way only.
fn table_with_a_narrow_pass() -> TableLayout {
    let is_missing = |[east, south]: [i32; 2]| east.abs() < 20 && (south - NARROW_SOUTH).abs() > 4;
    let mut table = builtin_table();
    table.street_grid = Some(square_map(is_missing).0);
    table
}

/// The same with everybody in parties of two.
fn table_of_twos() -> TableLayout {
    let mut table = table_with_a_narrow_pass();
    let rules = &mut table.walkers.life;
    rules.household_size_pm = [0, 1_000, 0, 0, 0, 0];
    rules.group_size_pm = [0, 1_000, 0, 0, 0];
    (rules.mixed_party_pm, rules.dog_pm) = (0, 0);
    table
}

/// Flat maps with everybody in parties of two, by who the two are.
fn flat_tables_of_twos() -> [(&'static str, TableLayout); 2] {
    [
        ("two grown people", 0),
        ("a grown person and a child", 1_000),
    ]
    .map(|(who, child_pm)| {
        let mut table = table_of_twos();
        table.walkers.life.child_pm = child_pm;
        table.street_grid = Some(square_map(|_| false).0);
        (who, table)
    })
}

/// One court of full width, and a narrow way from its middle that ends in a place for parties.
fn court_with_a_dead_end() -> Vec<AreaPlan> {
    let [west, east] = COURTS_EAST;
    plans(&[&format!(
        r#"(
            name: "a court and a narrow way", people: 8,
            runs: [(({west}, 45), ({west}, 175))],
            narrow_runs: [(
                run: (({west}, {NARROW_SOUTH}), ({east}, {NARROW_SOUTH})),
                half_width: {NARROW_HALF_WIDTH},
            )],
        )"#
    )])
}

fn courts_life(table: &TableLayout, people: u16) -> StreetLife {
    life_on(table, &courts(people)).unwrap_or_else(|error| panic!("{error}"))
}

/// The people of every shipped area in the installed city, if there is one.
fn shipped_life() -> Option<StreetLife> {
    let (table, residents) = (installed_table()?, ResidentRules::shipped());
    Some(StreetLife::on(&table, areas_on(&table), &residents).expect("people"))
}

fn is_on_the_narrow_way(at: Point) -> bool {
    at[0].abs() < 18.0
}

/// Whether somebody walks along a court, clear of the narrow way and of the ways into the places.
fn is_along_a_court(moment: &Moment) -> bool {
    let [east, south] = moment.at;
    let off_middle_m = COURTS_EAST.map(|court| (east - court as f32).abs());
    moment.facing[1].abs() > 0.999
        && off_middle_m[0].min(off_middle_m[1]) < HALF_WIDTH_M
        && (south - NARROW_SOUTH as f32).abs() > CHANGES_WITHIN_M
}

#[test]
fn ground_for_a_narrow_way_only_carries_it_and_no_wide_one() {
    let (table, room) = (table_with_a_narrow_pass(), ResidentRules::shipped().berth);
    assert!(proven_areas(&table, &room, &courts_with_wide_ways_only(8)).is_err());
    let areas = proven_areas(&table, &room, &courts(8)).expect("the narrow way is carried");
    let streets = areas[0].streets.as_ref().expect("ways");
    // Two courts, each cut in two where the narrow way meets it, and that way.
    assert_eq!(streets.lanes.len(), 5);
}

#[test]
fn two_walk_in_file_on_the_narrow_way_and_side_by_side_in_the_courts() {
    let mut life = courts_life(&table_of_twos(), 8);
    let walkers: Vec<Walker> = life.walkers().cloned().collect();
    let mut parties: BTreeMap<usize, Vec<&Walker>> = BTreeMap::new();
    for walker in &walkers {
        parties
            .entry(life.party_of(walker.id))
            .or_default()
            .push(walker);
    }
    let (mut in_file, mut abreast) = (BTreeSet::new(), BTreeSet::new());
    for step in 0..=STEPS {
        let clock_s = f32::from(step) * STEP_S;
        life.advance(clock_s);
        for (&party, two) in &parties {
            let [one, other] = two[..] else {
                panic!("party {party} has {} people", two.len());
            };
            let both = [one, other].map(|walker| life.moment(walker.id, clock_s));
            if both.iter().any(|moment| moment.state.speed_mps == 0.0) {
                continue;
            }
            let [east_m, south_m] = [0, 1].map(|axis| (both[0].at[axis] - both[1].at[axis]).abs());
            let bodies_m = one.reach_m + other.reach_m;
            if both.iter().all(|moment| is_on_the_narrow_way(moment.at)) {
                assert!(
                    south_m < 0.01 && east_m > bodies_m,
                    "party {party} at {clock_s}: {both:?}"
                );
                assert!(both.iter().all(|moment| !moment.state.is_beside));
                in_file.insert(party);
            } else if both.iter().all(is_along_a_court) {
                // Between two corners the outer one may stay behind by what one of them costs: as
                // far as the two walk apart.
                assert!(
                    south_m < east_m + 0.01 && east_m > bodies_m,
                    "party {party} at {clock_s}: {both:?}"
                );
                assert!(both.iter().all(|moment| moment.state.is_beside));
                abreast.insert(party);
            }
        }
    }
    let all: BTreeSet<usize> = parties.keys().copied().collect();
    assert_eq!(in_file, all, "every party takes the narrow way");
    assert_eq!(abreast, all, "every party walks two abreast");
}

#[test]
fn nobody_jumps_or_touches_anybody_over_a_narrow_way() {
    for table in [table_of_twos(), table_with_a_narrow_pass()] {
        let grid = table.street_grid.as_ref().expect("a map");
        let walk = Walk::of(courts_life(&table, 14), grid);
        walk.assert_nobody_met("two courts and a narrow way");
        assert!(walk.areas["two courts"].fewest_trips() > 0);
    }
}

/// Fails if the change of rows makes anybody late or early: the timetable would then say that they
/// stand while they still walk, or move them to their place at the end.
#[test]
fn a_party_over_the_narrow_way_is_at_its_next_stop_on_the_timetables_time_to_the_bit() {
    /// Less than a clock of ten minutes tells apart from the time itself, many times over.
    const JUST_AFTER_S: f32 = 1e-3;
    /// Rounding of a place. Whoever still walks goes forty times as far in that time.
    const SAME_PLACE_M: f32 = 1e-4;
    let longest_step_m = 2.0 * JUST_AFTER_S * ResidentRules::shipped().fastest_pace_m_s();
    let table = table_with_a_narrow_pass();
    let (mut fine, mut coarse) = (courts_life(&table, 14), courts_life(&table, 14));
    let walkers: Vec<Walker> = fine.walkers().cloned().collect();
    // Whose last walk ends when, and whether it led over the narrow way.
    let mut walks: BTreeMap<_, (f32, bool)> = BTreeMap::new();
    let mut arrived_over_it = 0;
    for step in 0..=STEPS {
        let clock_s = f32::from(step) * STEP_S;
        fine.advance(clock_s);
        for id in walkers.iter().map(|walker| walker.id) {
            let moment = fine.moment(id, clock_s);
            if moment.state.activity == Activity::Walk {
                let ends_s = moment.state.ends_s;
                let took_it = walks
                    .get(&id)
                    .is_some_and(|&(end_s, took_it)| took_it && end_s == ends_s);
                walks.insert(id, (ends_s, took_it || is_on_the_narrow_way(moment.at)));
            } else if let Some((ends_s, took_it)) = walks.remove(&id) {
                let there = fine.moment(id, ends_s + JUST_AFTER_S);
                let moved_m = distance(there.at, moment.at);
                // Before a bench they turn round on the spot to sit down.
                let is_at_a_bench = fine.before_its_bench(id).is_some();
                assert!(
                    moved_m < SAME_PLACE_M || is_at_a_bench,
                    "{id:?} at {ends_s}: {moved_m} m"
                );
                let just_before = fine.moment(id, ends_s - JUST_AFTER_S);
                let step_m = distance(just_before.at, there.at);
                assert!(step_m < longest_step_m, "{id:?} at {ends_s}: {step_m} m");
                assert_eq!(there.state.speed_mps, 0.0, "{id:?} at {ends_s}");
                arrived_over_it += usize::from(took_it);
            }
        }
        if step % 140 == 0 {
            coarse.advance(clock_s);
            for id in walkers.iter().map(|walker| walker.id) {
                assert_eq!(fine.moment(id, clock_s), coarse.moment(id, clock_s));
            }
        }
    }
    assert!(arrived_over_it > 0);
}

/// Fails if somebody has a longer way than their party's clock counts, round a corner, across to the
/// middle or out of a place: they then walk the faster for it. A trip over wide ways only does not
/// count: `todo-new.md`, "Two abreast hurry round the corner at a slanted bench".
#[test]
fn nobody_hurries_on_a_trip_over_a_narrow_way() {
    /// Rounding of two places a twentieth of a second apart.
    const HASTE: f32 = 1.01;
    let mut life = courts_life(&table_of_twos(), 8);
    let walkers: Vec<Walker> = life.walkers().cloned().collect();
    let mut before: Vec<Moment> = Vec::new();
    let (mut steps, mut most_haste) = (0, 0.0_f32);
    for step in 0..=STEPS {
        let clock_s = f32::from(step) * STEP_S;
        life.advance(clock_s);
        let now: Vec<Moment> = walkers
            .iter()
            .map(|walker| life.moment(walker.id, clock_s))
            .collect();
        for ((was, is), walker) in before.iter().zip(&now).zip(&walkers) {
            let pace_m_s = was.state.speed_mps.max(is.state.speed_mps);
            if pace_m_s > 0.0 && life.takes_a_narrow_way(walker.id) {
                most_haste = most_haste.max(distance(was.at, is.at) / STEP_S / pace_m_s);
                steps += 1;
            }
        }
        before = now;
    }
    say(&format!("two courts: at most {most_haste} times the pace"));
    assert!(steps > 0 && most_haste <= HASTE, "{most_haste}");
}

/// Fails if two who stand side by side at the end of a narrow way cannot get into file from there:
/// no way out is then free to them and they stand for good.
#[test]
fn two_come_back_from_the_end_of_a_narrow_way() {
    /// An hour: a party of a court with many places goes to the end now and then only.
    const HALF_SECONDS: u16 = 7_200;
    let near_the_end = COURTS_EAST[1] as f32 - 2.0 * HALF_WIDTH_M;
    let in_the_court = COURTS_EAST[0] as f32 + HALF_WIDTH_M;
    for (who, table) in flat_tables_of_twos() {
        let mut life = life_on(&table, &court_with_a_dead_end()).expect("people");
        let ids: Vec<WalkerId> = life.walkers().map(|walker| walker.id).collect();
        let mut at_the_end = BTreeSet::new();
        let (mut went, mut came_back) = (0, 0);
        for half_second in 0..=HALF_SECONDS {
            let clock_s = f32::from(half_second) * 0.5;
            life.advance(clock_s);
            for &id in &ids {
                let moment = life.moment(id, clock_s);
                if moment.at[0] > near_the_end && moment.state.speed_mps == 0.0 {
                    went += usize::from(at_the_end.insert(id));
                } else if moment.at[0] < in_the_court && at_the_end.remove(&id) {
                    came_back += 1;
                }
            }
        }
        say(&format!(
            "{who}: {went} went to the end, {came_back} came back"
        ));
        assert!(came_back > 0, "{who}: {went} went");
    }
}

#[test]
fn nobody_stands_for_long_or_touches_anybody_at_the_end_of_a_narrow_way() {
    for (who, table) in flat_tables_of_twos() {
        let life = life_on(&table, &court_with_a_dead_end()).expect("people");
        let walk = Walk::of(life, table.street_grid.as_ref().expect("a map"));
        walk.assert_nobody_met(who);
        assert!(walk.areas["a court and a narrow way"].fewest_trips() > 0);
    }
}

/// Says how many trips each of `trips` leaves free, and what is wrong with them: a place without a
/// free way in or out, somebody who could touch those at another place on it, or somebody who has to
/// hurry.
fn faults_of(name: &str, trips: &[Trips]) -> Vec<String> {
    /// Rounding of a leg of a few metres on a map of a kilometre.
    const HASTE: f32 = 1.001;
    let parties: BTreeMap<usize, (usize, bool)> = trips
        .iter()
        .map(|one| (one.party, (one.people, one.has_a_child)))
        .collect();
    let with_a_child = parties.values().filter(|(_, has_a_child)| *has_a_child);
    let free: usize = trips.iter().map(|one| one.free).sum();
    let refused: usize = trips.iter().map(|one| one.refused).sum();
    let paces = || trips.iter().flat_map(|one| one.paces);
    let slowest = paces().fold(f32::INFINITY, f32::min);
    let fastest = paces().fold(0.0, f32::max);
    say(&format!(
        "{name}: {} parties at its narrow ways, {} with a child, people {:?}; {free} trips free, \
         {refused} refused, from {slowest} to {fastest} times the pace",
        parties.len(),
        with_a_child.count(),
        parties
            .values()
            .map(|(people, _)| people)
            .collect::<Vec<_>>(),
    ));
    let faulty = trips
        .iter()
        .filter(|one| one.free == 0 || !one.touches.is_empty() || one.paces[1] > HASTE);
    faulty
        .map(|one| {
            format!(
                "{name}: party {} of {}, child {}, at {:?}, out {}, turned round {}: {} free, {} \
                 refused, paces {:?}, {:?}",
                one.party,
                one.people,
                one.has_a_child,
                one.place,
                one.leads_out,
                one.is_turned_round,
                one.free,
                one.refused,
                one.paces,
                one.touches.first(),
            )
        })
        .collect()
}

/// Every party in both its orders, out of every place at a narrow way and into it.
#[test]
fn every_party_has_a_way_out_of_every_place_at_a_narrow_way_and_into_it() {
    let mut faults = Vec::new();
    for (who, table) in flat_tables_of_twos() {
        let life = life_on(&table, &court_with_a_dead_end()).expect("people");
        let trips = trips_at_narrow_ways(&life, "a court and a narrow way");
        assert!(!trips.is_empty());
        faults.extend(faults_of(who, &trips));
    }
    if let Some(life) = shipped_life() {
        for (name, parties) in [("the north-east terrace", 5), ("the north-west field", 17)] {
            let trips = trips_at_narrow_ways(&life, name);
            let who: BTreeSet<usize> = trips.iter().map(|one| one.party).collect();
            assert_eq!(who.len(), parties, "{name}");
            faults.extend(faults_of(name, &trips));
        }
    }
    let few: Vec<&String> = faults.iter().take(40).collect();
    assert!(faults.is_empty(), "{} faults: {few:#?}", faults.len());
}

/// How long people of one area stood on one spot, and how often in a row their party found no way.
#[derive(Default)]
struct Rests {
    longest_s: u16,
    most_waits_in_a_row: u64,
}

/// An hour of everybody who walks the streets, by area. Who sits is left out.
fn rests_by_area(life: &mut StreetLife) -> BTreeMap<String, Rests> {
    let walkers: Vec<(WalkerId, String)> = life
        .walkers()
        .map(|walker| (walker.id, life.area_of(walker.id).to_owned()))
        .collect();
    let mut stands: BTreeMap<WalkerId, (Point, u16)> = BTreeMap::new();
    let mut rests: BTreeMap<String, Rests> = BTreeMap::new();
    for second in 0..=3_600_u16 {
        let clock_s = f32::from(second);
        life.advance(clock_s);
        for (id, area) in &walkers {
            let moment = life.moment(*id, clock_s);
            let (at, since) = stands.entry(*id).or_insert((moment.at, second));
            let sits = moment.state.activity == Activity::Sit;
            if sits || distance(*at, moment.at) > ROUNDING_M {
                (*at, *since) = (moment.at, second);
            }
            let rest = rests.entry(area.clone()).or_default();
            rest.longest_s = rest.longest_s.max(second - *since);
            rest.most_waits_in_a_row = rest.most_waits_in_a_row.max(life.waits_in_a_row(*id));
        }
    }
    rests
}

/// Fails if somebody at a narrow way finds no trip on which their party keeps apart: they then stand
/// longer than people anywhere in the city may.
///
/// The square is the nearest to the limit of 120 s, with 115 s in R25 on 31/12/2026: parties wait there
/// for a free way up to 47 times in a row. The two linked areas reach 56 s and 50 s.
#[test]
fn nobody_of_any_shipped_area_stands_too_long_in_an_hour() {
    let Some(mut life) = shipped_life() else {
        return;
    };
    let rests = rests_by_area(&mut life);
    for (area, rest) in &rests {
        say(&format!(
            "an hour of {area}: the longest rest {} s, no free trip {} times in a row at most",
            rest.longest_s, rest.most_waits_in_a_row
        ));
    }
    for (area, rest) in &rests {
        assert!(f32::from(rest.longest_s) <= LONGEST_STAY_S, "{area}");
    }
}

/// Everybody of each area and all they do in ten minutes, in one sum an area.
fn sums_by_area(life: &mut StreetLife) -> BTreeMap<String, String> {
    let walkers: Vec<Walker> = life.walkers().cloned().collect();
    let mut digests: BTreeMap<String, Sha256> = BTreeMap::new();
    for half_second in 0..=1_200_u16 {
        let clock_s = f32::from(half_second) * 0.5;
        life.advance(clock_s);
        for walker in &walkers {
            let area = life.area_of(walker.id).to_owned();
            let moment = life.moment(walker.id, clock_s);
            digests
                .entry(area)
                .or_default()
                .update(format!("{:?} {moment:?}", walker.id));
        }
    }
    let digests = digests.into_iter();
    digests
        .map(|(area, digest)| (area, format!("{:x}", digest.finalize())))
        .collect()
}

/// It says the sums, so that two versions of the game can be compared: an area whose ways stayed
/// the same keeps its own.
#[test]
fn ten_minutes_of_every_shipped_area_come_out_the_same_again() {
    let (Some(mut one), Some(mut other)) = (shipped_life(), shipped_life()) else {
        return;
    };
    let [once, again] = [sums_by_area(&mut one), sums_by_area(&mut other)];
    for (area, sum) in &once {
        say(&format!("ten minutes of {area}: {sum}"));
    }
    assert_eq!(once, again);
}

/// Where somebody of a linked area is: on its own wide ways or at the far end of the link.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Own,
    Far,
}

/// The ends of the narrow ways of `plan` that lie on no other of its ways.
fn far_ends(plan: &AreaPlan) -> Vec<Point> {
    let ways: Vec<[Point; 2]> = plan.ways().map(|way| way.run.map(map_point)).collect();
    let narrow = plan.narrow_runs.iter().flat_map(|narrow| narrow.run);
    let meets = |end: Point| {
        ways.iter()
            .filter(|way| off_path_m(*way, end) == 0.0)
            .count()
    };
    narrow
        .map(map_point)
        .filter(|&end| meets(end) == 1)
        .collect()
}

fn side_of_the_link(plan: &AreaPlan, far: &[Point], at: Point) -> Option<Side> {
    /// Who waits at a dead end stands no farther from it than this.
    const AT_THE_END_M: f32 = 15.0;
    let is_far = far.iter().any(|&end| distance(end, at) < AT_THE_END_M);
    let mut wide = plan.runs.iter().map(|run| run.map(map_point));
    let is_own = wide.any(|way| off_path_m(&way, at) < plan.half_width_m());
    match (is_far, is_own) {
        (true, _) => Some(Side::Far),
        (_, true) => Some(Side::Own),
        _ => None,
    }
}

/// Who went to the far end of an area's link and who came from it, once for each time.
#[derive(Default)]
struct Crossings {
    there: Vec<WalkerId>,
    back: Vec<WalkerId>,
}

/// An hour of the areas `linked`, each with the far ends of its narrow ways.
fn crossings_by_area(
    life: &mut StreetLife,
    linked: &BTreeMap<String, (AreaPlan, Vec<Point>)>,
) -> BTreeMap<String, Crossings> {
    let people = life.walkers().filter(|walker| walker.role != Role::Dog);
    let people: Vec<(WalkerId, String)> = people
        .map(|walker| (walker.id, life.area_of(walker.id).to_owned()))
        .filter(|(_, area)| linked.contains_key(area))
        .collect();
    let mut sides: BTreeMap<WalkerId, Side> = BTreeMap::new();
    let mut crossings: BTreeMap<String, Crossings> = BTreeMap::new();
    for second in 0..=3_600_u16 {
        let clock_s = f32::from(second);
        life.advance(clock_s);
        for (id, area) in &people {
            let (plan, far) = &linked[area];
            let Some(side) = side_of_the_link(plan, far, life.moment(*id, clock_s).at) else {
                continue;
            };
            if sides.insert(*id, side).is_some_and(|before| before != side) {
                let crossings = crossings.entry(area.clone()).or_default();
                match side {
                    Side::Far => crossings.there.push(*id),
                    Side::Own => crossings.back.push(*id),
                }
            }
        }
    }
    crossings
}

/// People go over every link, and they come back.
#[test]
fn people_use_every_shipped_link_in_both_directions() {
    let Some(mut life) = shipped_life() else {
        return;
    };
    let linked: BTreeMap<String, (AreaPlan, Vec<Point>)> = areas::shipped()
        .into_iter()
        .filter(|plan| !plan.narrow_runs.is_empty())
        .map(|plan| (plan.name.clone(), (plan.clone(), far_ends(&plan))))
        .collect();
    let mut crossings = crossings_by_area(&mut life, &linked);
    let different = |ids: &[WalkerId]| ids.iter().collect::<BTreeSet<_>>().len();
    for name in linked.keys() {
        let Crossings { there, back } = crossings.remove(name).unwrap_or_default();
        say(&format!(
            "the link of {name} in an hour: {} people go there {} times, {} come back {} times",
            different(&there),
            there.len(),
            different(&back),
            back.len()
        ));
        assert!(!there.is_empty() && !back.is_empty(), "{name}");
    }
}
