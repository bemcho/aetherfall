//! All the residents walk the city's ways for ten minutes, on a flat map and on the installed
//! city: always on ground, never a jump, nobody into a stranger or a companion, no two parties
//! standing too close, at least half of the parties on their way, a trip that ends on the great
//! stair and nobody long on one spot. The city's ways lead to no plaza, so no game is played on
//! them.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::PathBuf,
};

use sha2::{Digest, Sha256};

use super::{
    super::{Area, Berth, BerthSize, Point, Stop, Streets, distance, off_path_m},
    CITY_NORTH_WEST, WaysError,
    areas::{self, AreaPlan},
    benches::Benches,
    berths, carried_areas, city_areas, proven_lanes, proven_ways, stair,
    tests::{square_map, square_runs},
    with_places,
};
use crate::home::{
    city_scale::CityScale,
    ground::StreetGrid,
    layout::{TableLayout, builtin_table},
    walkers::{
        figures::ResidentRules,
        life::{Activity, Moment, Role, StreetLife, Walker},
    },
};

const STEP_S: f32 = 0.05;
/// Ten minutes of steps.
const STEPS: u16 = 12_000;
/// What two f32 places may lose of a distance.
const ROUNDING_M: f32 = 1e-3;
/// The longest anybody stays on one spot.
const LONGEST_STAY_S: f32 = 120.0;
/// The people shown by day.
const SHOWN_BY_DAY: u16 = 54;

/// Writes to the error stream itself: the test harness keeps back what `eprintln!` writes when a
/// test passes.
fn say(line: &str) {
    std::io::stderr()
        .write_all(format!("{line}\n").as_bytes())
        .expect("the error stream takes a line");
}

fn flat_city_life(table: &TableLayout, grid: &StreetGrid, origin: [i32; 2]) -> StreetLife {
    let residents = ResidentRules::shipped();
    let streets = proven_ways(grid, origin, &square_runs(), &residents.berth)
        .expect("a flat map carries the city's ways");
    StreetLife::on(table, vec![Area::whole(streets)], &residents).expect("room for every party")
}

/// What ten minutes showed: what broke a rule, how often two walked into each other and how busy
/// the ways were.
struct Walk {
    /// The rules the residents keep.
    residents: ResidentRules,
    faults: Vec<String>,
    /// Times two people of different parties came closer than their reaches, one of them
    /// walking, and for how many steps in all.
    meetings: usize,
    meeting_samples: usize,
    /// Times two companions were closer than they are side by side, over all steps.
    companion_samples: usize,
    parties: usize,
    /// Summed over the steps: parties on their way, and the shown people who walk and stand.
    parties_on_way: usize,
    people_walking: usize,
    people_standing: usize,
    /// The least room between the bodies of two of different parties.
    nearest_strangers_m: f32,
    /// The longest anybody has stayed on one spot.
    longest_stay_s: f32,
    /// The trips that ended on the great stair, by party and arrival time.
    trips_to_the_stair: BTreeSet<(usize, u32)>,
    /// The parties that have come to a place since the walk began.
    arrived: BTreeSet<usize>,
    /// The visits to benches: by bench and arrival time, how many sat there.
    visits: BTreeMap<([u32; 2], u32), usize>,
    /// Summed over the steps: parties on a bench.
    parties_sitting: usize,
    longest_visit_s: f32,
}

impl Walk {
    fn of(mut life: StreetLife, grid: &StreetGrid) -> Self {
        let residents = ResidentRules::shipped();
        // The front row goes no faster than the fastest pace; the outer file of a turn covers up
        // to twice the way of the front.
        let longest_step_m = residents.fastest_pace_m_s() * 2.0 * STEP_S;
        let walkers: Vec<Walker> = life.walkers().cloned().collect();
        let parties: BTreeSet<usize> = walkers.iter().map(|w| life.party_of(w.id)).collect();
        let mut walk = Self {
            residents,
            parties: parties.len(),
            faults: Vec::new(),
            meetings: 0,
            meeting_samples: 0,
            companion_samples: 0,
            parties_on_way: 0,
            people_walking: 0,
            people_standing: 0,
            nearest_strangers_m: f32::INFINITY,
            longest_stay_s: 0.0,
            trips_to_the_stair: BTreeSet::new(),
            arrived: BTreeSet::new(),
            visits: BTreeMap::new(),
            parties_sitting: 0,
            longest_visit_s: 0.0,
        };
        let mut sizes = BTreeMap::new();
        for walker in &walkers {
            *sizes.entry(life.party_of(walker.id)).or_insert(0) += 1;
        }
        let mut spots: Vec<(Point, f32)> = vec![([f32::INFINITY; 2], 0.0); walkers.len()];
        let mut before: Vec<Moment> = Vec::new();
        let mut meeting = BTreeSet::new();
        for step in 0..=STEPS {
            let clock_s = f32::from(step) * STEP_S;
            life.advance(clock_s);
            let now: Vec<Moment> = walkers
                .iter()
                .map(|walker| life.moment(walker.id, clock_s))
                .collect();
            for (walker, moment) in walkers.iter().zip(&now) {
                if grid.street_height_m(moment.at).is_none() {
                    let id = walker.id;
                    walk.faults
                        .push(format!("{id:?} off the ground at {clock_s}: {moment:?}"));
                }
            }
            for ((walker, was), is) in walkers.iter().zip(&before).zip(&now) {
                let step_m = distance(was.at, is.at);
                if step_m > longest_step_m {
                    let id = walker.id;
                    walk.faults
                        .push(format!("{id:?} jumps {step_m} m at {clock_s}"));
                }
            }
            walk.count_who_walks(&life, &walkers, &now);
            meeting = walk.compare_parties(&life, &walkers, &now, &meeting, clock_s);
            walk.compare_companions(&life, &walkers, &now, clock_s);
            walk.watch_the_places(&life, &walkers, &now, &sizes);
            walk.time_the_stays(&now, &mut spots, clock_s);
            walk.count_who_sits(&life, &walkers, &now, &sizes);
            before = now;
        }
        walk
    }

    fn count_who_walks(&mut self, life: &StreetLife, walkers: &[Walker], now: &[Moment]) {
        let mut on_way = BTreeSet::new();
        let shows: Vec<bool> = life.parties_among(SHOWN_BY_DAY).collect();
        for (walker, moment) in walkers.iter().zip(now) {
            let walks = moment.state.speed_mps > 0.0;
            if walks {
                on_way.insert(life.party_of(walker.id));
            }
            if walker.role != Role::Dog && shows[life.party_of(walker.id)] {
                self.people_walking += usize::from(walks);
                self.people_standing += usize::from(!walks);
            }
        }
        self.parties_on_way += on_way.len();
    }

    /// Checks that no party of two or more goes to a place for one, and notes the trips that
    /// have ended on the great stair.
    fn watch_the_places(
        &mut self,
        life: &StreetLife,
        walkers: &[Walker],
        now: &[Moment],
        sizes: &BTreeMap<usize, usize>,
    ) {
        for (walker, moment) in walkers.iter().zip(now) {
            let party = life.party_of(walker.id);
            let berth = life.destination_of(walker.id).berth;
            let berth = berth.expect("every stop of the city has a berth");
            if berth.size == BerthSize::Alone && sizes[&party] > 1 {
                let id = walker.id;
                self.faults
                    .push(format!("{id:?} of a party goes to a place for one"));
            }
            let is_there = matches!(moment.state.activity, Activity::Stand | Activity::Greet);
            let has_arrived = is_there && moment.state.started_s > 0.0;
            if has_arrived {
                self.arrived.insert(party);
            }
            if has_arrived && stair::height_m(berth.at).is_some() {
                self.trips_to_the_stair
                    .insert((party, moment.state.started_s.to_bits()));
            }
        }
    }

    fn count_who_sits(
        &mut self,
        life: &StreetLife,
        walkers: &[Walker],
        now: &[Moment],
        sizes: &BTreeMap<usize, usize>,
    ) {
        let mut sitting = BTreeSet::new();
        for (walker, moment) in walkers.iter().zip(now) {
            if moment.state.activity != Activity::Sit {
                continue;
            }
            let party = life.party_of(walker.id);
            sitting.insert(party);
            let berth = life.destination_of(walker.id).berth;
            let bench = berth.expect("a bench has a place").at.map(f32::to_bits);
            let started_s = moment.state.started_s;
            self.visits
                .insert((bench, started_s.to_bits()), sizes[&party]);
            let lasts_s = moment.state.ends_s - started_s;
            self.longest_visit_s = self.longest_visit_s.max(lasts_s);
        }
        self.parties_sitting += sitting.len();
    }

    /// How many visits each bench had, and how many of them were by two.
    fn say_the_visits(&self, place: &str) {
        let mut benches: BTreeMap<[u32; 2], [usize; 2]> = BTreeMap::new();
        for (&(bench, _), &people) in &self.visits {
            let [all, by_two] = benches.entry(bench).or_default();
            *all += 1;
            *by_two += usize::from(people == 2);
        }
        let benches: Vec<String> = benches
            .iter()
            .map(|(bench, [all, by_two])| {
                format!("{:?}: {all}, {by_two} by two", bench.map(f32::from_bits))
            })
            .collect();
        say(&format!(
            "{place}: on average {:.1} parties sit, {} visits in all, the longest {:.0} s; {}",
            self.parties_sitting as f32 / (f32::from(STEPS) + 1.0),
            self.visits.len(),
            self.longest_visit_s,
            benches.join("; "),
        ));
    }

    /// The stays on the feet: who sits is timed by their visit.
    fn time_the_stays(&mut self, now: &[Moment], spots: &mut [(Point, f32)], clock_s: f32) {
        for (moment, (spot, since_s)) in now.iter().zip(spots) {
            let sits = moment.state.activity == Activity::Sit;
            if sits || distance(*spot, moment.at) > ROUNDING_M {
                (*spot, *since_s) = (moment.at, clock_s);
            }
            self.longest_stay_s = self.longest_stay_s.max(clock_s - *since_s);
        }
    }

    /// Checks every two walkers of different parties, and gives the pairs that are now into
    /// each other.
    fn compare_parties(
        &mut self,
        life: &StreetLife,
        walkers: &[Walker],
        now: &[Moment],
        meeting: &BTreeSet<(usize, usize)>,
        clock_s: f32,
    ) -> BTreeSet<(usize, usize)> {
        let mut into_each_other = BTreeSet::new();
        for (a, first) in walkers.iter().enumerate() {
            for (b, second) in walkers.iter().enumerate().skip(a + 1) {
                if life.party_of(first.id) == life.party_of(second.id) {
                    continue;
                }
                let room_m = distance(now[a].at, now[b].at) - first.reach_m - second.reach_m;
                self.nearest_strangers_m = self.nearest_strangers_m.min(room_m);
                let both_stand = now[a].state.speed_mps == 0.0 && now[b].state.speed_mps == 0.0;
                let standing_room_m = self.residents.berth.between_parties_m;
                let least_m = if both_stand { standing_room_m } else { 0.0 };
                if room_m < least_m {
                    let ids = (first.id, second.id);
                    self.faults
                        .push(format!("{ids:?} {room_m} m apart at {clock_s}"));
                    into_each_other.insert((a, b));
                }
            }
        }
        self.meetings += into_each_other.difference(meeting).count();
        self.meeting_samples += into_each_other.len();
        into_each_other
    }

    /// Checks every two walkers of one party: they are never closer than when they walk side by
    /// side, their reaches and the room between shoulders.
    fn compare_companions(
        &mut self,
        life: &StreetLife,
        walkers: &[Walker],
        now: &[Moment],
        clock_s: f32,
    ) {
        for (a, first) in walkers.iter().enumerate() {
            for (b, second) in walkers.iter().enumerate().skip(a + 1) {
                if life.party_of(first.id) != life.party_of(second.id) {
                    continue;
                }
                let shoulders_m = self.residents.body_room.shoulders_m;
                let least_m = first.reach_m + second.reach_m + shoulders_m;
                let room_m = distance(now[a].at, now[b].at) - least_m;
                if room_m < -ROUNDING_M {
                    let both = [(first.id, &now[a]), (second.id, &now[b])];
                    self.faults
                        .push(format!("companions {both:?} {room_m} m at {clock_s}"));
                    self.companion_samples += 1;
                }
            }
        }
    }

    /// The mean over the steps of what was summed over them.
    fn mean(sum: usize) -> f32 {
        sum as f32 / (f32::from(STEPS) + 1.0)
    }

    /// Checks that nobody came into anybody, off the ground or to a place too small, and gives what
    /// the ten minutes showed.
    fn assert_nobody_met(&self, place: &str) -> String {
        let mean = Self::mean;
        let summary = format!(
            "{place}: {} meetings of strangers, {:.1} pair-seconds, the nearest {:.3} m apart, \
             {:.1} pair-seconds of companions too close; on average {:.1} of {} parties on their \
             way, {:.1} shown people walking and {:.1} standing; {} trips ended on the great \
             stair, the longest stay on one spot was {:.1} s",
            self.meetings,
            self.meeting_samples as f32 * STEP_S,
            self.nearest_strangers_m,
            self.companion_samples as f32 * STEP_S,
            mean(self.parties_on_way),
            self.parties,
            mean(self.people_walking),
            mean(self.people_standing),
            self.trips_to_the_stair.len(),
            self.longest_stay_s,
        );
        say(&summary);
        let first: Vec<&String> = self.faults.iter().take(5).collect();
        assert!(
            self.faults.is_empty(),
            "{} faults, first {first:#?}; {summary}",
            self.faults.len()
        );
        summary
    }

    fn assert_kept_the_rules(&self, place: &str) {
        let summary = self.assert_nobody_met(place);
        let mean = Self::mean;
        // Who sits on a bench is not idle either.
        let busy = self.parties_on_way + self.parties_sitting;
        assert!(mean(busy) * 2.0 >= self.parties as f32, "{summary}");
        assert!(!self.trips_to_the_stair.is_empty(), "{summary}");
        assert!(self.longest_stay_s <= LONGEST_STAY_S, "{summary}");
    }
}

#[test]
fn the_residents_keep_their_rules_for_ten_minutes_on_a_flat_map() {
    let table = builtin_table();
    let (grid, origin) = square_map(|_| false);
    Walk::of(flat_city_life(&table, &grid, origin), &grid).assert_kept_the_rules("flat map");
}

#[test]
fn a_jump_of_the_clock_leaves_everybody_where_small_steps_do() {
    let table = builtin_table();
    let (grid, origin) = square_map(|_| false);
    let mut stepped = flat_city_life(&table, &grid, origin);
    let mut jumped = flat_city_life(&table, &grid, origin);
    let end_s = 600.0;
    for half_second in 0..=1_200_u16 {
        stepped.advance(f32::from(half_second) * 0.5);
    }
    jumped.advance(end_s);
    for walker in stepped.walkers() {
        let id = walker.id;
        assert_eq!(
            stepped.moment(id, end_s),
            jumped.moment(id, end_s),
            "{id:?}"
        );
    }
}

/// The installed release, or the one `AETHERFALL_CITY_DIR` names.
fn installed_city() -> Option<PathBuf> {
    std::env::var_os("AETHERFALL_CITY_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            let data = std::env::home_dir()?.join(".local/share/aetherfall");
            Some(data.join(crate::home::art::city::INSTALLED.folder_in_data))
        })
        .filter(|city| city.is_dir())
}

/// The installed city's table, or a line that says the test was skipped.
fn installed_table() -> Option<TableLayout> {
    let Some(city) = installed_city() else {
        say("skipped: no city is installed");
        return None;
    };
    Some(TableLayout::of_installed_city(&city).expect("the installed city's table"))
}

fn areas_on(table: &TableLayout) -> Vec<Area> {
    let room = ResidentRules::shipped().berth;
    city_areas(table, &room).unwrap_or_else(|error| panic!("{error}"))
}

/// The installed city's table and the ways of the square.
fn installed_ways() -> Option<(TableLayout, Streets)> {
    let table = installed_table()?;
    let square = areas_on(&table).swap_remove(0);
    assert_eq!(square.name, areas::shipped()[0].name);
    Some((table, square.streets))
}

#[test]
fn the_residents_keep_their_rules_for_ten_minutes_in_the_installed_city() {
    let Some((table, streets)) = installed_ways() else {
        return;
    };
    let life = StreetLife::on(
        &table,
        vec![Area::whole(streets)],
        &ResidentRules::shipped(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let grid = table.street_grid.as_ref().expect("a city has a walk map");
    Walk::of(life, grid).assert_kept_the_rules("installed city");
}

/// The places to wait in and those before the benches.
fn places_of(streets: &Streets) -> [Vec<Berth>; 2] {
    let (benches, waits): (Vec<&Stop>, Vec<&Stop>) = streets
        .stops
        .iter()
        .partition(|stop| stop.is_before_a_bench());
    [waits, benches].map(|stops| stops.iter().filter_map(|stop| stop.berth).collect())
}

#[test]
fn every_place_in_the_installed_city_is_level_on_the_drawn_stair() {
    let Some((table, streets)) = installed_ways() else {
        return;
    };
    let grid = table.street_grid.as_ref().expect("a city has a walk map");
    let room = ResidentRules::shipped().berth;
    let [waits, benches] = places_of(&streets);
    let waits = waits
        .into_iter()
        .map(|place| (place, room.reach_of_m(place.size)));
    // Two stand before a bench, who reach less far than a party that waits.
    let benches = benches
        .into_iter()
        .map(|place| (place, Benches::shipped().side_m));
    let places: Vec<(Berth, f32)> = waits.chain(benches).collect();
    for &(place, reach_m) in &places {
        let differs_cm = berths::level_cm(grid, &streets, place.at, reach_m);
        assert!(
            differs_cm.is_some_and(|cm| cm <= (room.level_m * 100.0).round()),
            "{:?} differs by {differs_cm:?} cm within {reach_m} m",
            place.at
        );
    }
    say(&format!(
        "installed city: {} places, all level",
        places.len()
    ));
}

fn with_visits(visits_pm: u16) -> ResidentRules {
    let mut residents = ResidentRules::shipped();
    residents.benches.visits_pm = visits_pm;
    residents
}

#[test]
fn people_sit_on_the_benches_of_a_flat_map_and_keep_their_rules() {
    let table = builtin_table();
    let (grid, origin) = square_map(|_| false);
    let residents = with_visits(100);
    let lanes = proven_lanes(&grid, origin, &square_runs()).unwrap();
    let streets = with_places(&grid, origin, lanes, &residents.berth, &Benches::shipped()).unwrap();
    let life = StreetLife::on(&table, vec![Area::whole(streets)], &residents)
        .expect("room for every party");
    let walk = Walk::of(life, &grid);
    walk.say_the_visits("flat map");
    walk.assert_kept_the_rules("flat map");
    assert!(walk.visits.values().any(|&people| people == 1));
    assert!(walk.visits.values().any(|&people| people == 2));
}

/// How lively the square is with so many visits, for the choice of `visits_pm`.
#[test]
fn people_sit_on_the_benches_of_the_installed_city_and_keep_their_rules() {
    for visits_pm in [50, 100, 150] {
        let Some((table, streets)) = installed_ways() else {
            return;
        };
        let life = StreetLife::on(&table, vec![Area::whole(streets)], &with_visits(visits_pm))
            .unwrap_or_else(|error| panic!("{error}"));
        let grid = table.street_grid.as_ref().expect("a city has a walk map");
        let walk = Walk::of(life, grid);
        let place = format!("installed city, visits {visits_pm}");
        walk.say_the_visits(&place);
        walk.assert_kept_the_rules(&place);
        assert!(!walk.visits.is_empty(), "nobody sat down");
    }
}

/// How many places of `before` have none of their own within a real metre in `after`.
fn gone_from(before: &[Berth], after: &[Berth]) -> usize {
    let near_m = CityScale::shipped().metres(1.0);
    let mut left = after.to_vec();
    let mut gone = 0;
    for place in before {
        let off_m = |other: &Berth| distance(other.at, place.at);
        let same_size = left.iter().enumerate();
        let same_size = same_size.filter(|(_, other)| other.size == place.size);
        let nearest = same_size.min_by(|(_, one), (_, other)| off_m(one).total_cmp(&off_m(other)));
        match nearest.filter(|(_, other)| off_m(other) <= near_m) {
            Some((index, _)) => {
                left.swap_remove(index);
            }
            None => gone += 1,
        }
    }
    gone
}

#[test]
fn the_benches_of_the_installed_city_leave_the_parties_places_enough() {
    let Some((table, streets)) = installed_ways() else {
        return;
    };
    let grid = table.street_grid.as_ref().expect("a city has a walk map");
    let without = berths::places(
        grid,
        CITY_NORTH_WEST,
        &streets,
        &ResidentRules::shipped().berth,
        &Benches::none(),
    )
    .unwrap_or_else(|at| panic!("no room to wait at {at:?}"));
    let before: Vec<Berth> = without
        .berths
        .iter()
        .filter_map(|stop| stop.berth)
        .collect();
    let [after, benches] = places_of(&streets);
    say(&format!(
        "installed city: {} benches; {} places to wait, {} without the benches; {} of those have \
         none within a metre now",
        benches.len(),
        after.len(),
        before.len(),
        gone_from(&before, &after),
    ));
    assert_eq!(benches.len(), Benches::shipped().all.len());
    let life = StreetLife::on(
        &table,
        vec![Area::whole(streets)],
        &ResidentRules::shipped(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let walkers = life.walkers();
    let parties: BTreeSet<usize> = walkers.map(|walker| life.party_of(walker.id)).collect();
    let for_parties = after.iter().filter(|place| place.size == BerthSize::Party);
    assert!(for_parties.count() >= parties.len());
}

#[test]
fn each_landing_of_the_installed_citys_great_stair_has_a_place_for_one() {
    let Some((_, streets)) = installed_ways() else {
        return;
    };
    for [north_m, south_m] in [[182.5, 186.7], [227.0, 231.7]] {
        let is_on_it = |berth: Berth| {
            berth.size == BerthSize::Alone
                && (north_m..=south_m).contains(&berth.at[1])
                && stair::height_m(berth.at).is_some()
        };
        let mut places = streets.stops.iter().filter_map(|stop| stop.berth);
        assert!(
            places.any(is_on_it),
            "none from {north_m} to {south_m} south"
        );
    }
}

/// The shipped areas that the installed city has too little room for: with so many people every
/// place for a group would be taken, and nobody could go anywhere.
const WITHOUT_ROOM: [&str; 2] = [
    "the north-east terrace",
    "the terrace behind the Weigh House",
];

#[test]
fn every_shipped_area_has_its_people_in_the_installed_city_or_is_named_as_empty() {
    let Some(table) = installed_table() else {
        return;
    };
    let mut places = BTreeMap::new();
    for area in areas_on(&table) {
        let lengths_m = area.streets.lanes.iter().map(|lane| lane.length_m());
        let length_m: f32 = lengths_m.sum::<f32>() / CityScale::shipped().metres(1.0);
        let [waits, benches] = places_of(&area.streets);
        let for_groups = waits.iter().filter(|one| one.size == BerthSize::Party);
        let for_groups = for_groups.count();
        let said = format!(
            "{length_m:.0} real metres of ways, {} places to wait ({for_groups} for groups), \
             {} benches",
            waits.len(),
            benches.len()
        );
        places.insert(area.name, said);
    }
    let residents = ResidentRules::shipped();
    let life = StreetLife::on(&table, areas_on(&table), &residents).expect("people in the city");
    let mut people: BTreeMap<&str, u16> = BTreeMap::new();
    for walker in life.walkers().filter(|walker| walker.role != Role::Dog) {
        *people.entry(life.area_of(walker.id)).or_default() += 1;
    }
    let mut empty = Vec::new();
    for plan in areas::shipped() {
        let name = plan.name.as_str();
        let lives_here = people.get(name).copied();
        let ways = places.get(name).map_or("not carried", String::as_str);
        say(&format!(
            "{name}: {} people; {ways}",
            lives_here.unwrap_or(0)
        ));
        match lives_here {
            Some(count) => assert_eq!(count, plan.people, "{name}"),
            None => empty.push(plan.name),
        }
    }
    assert_eq!(empty, WITHOUT_ROOM);
}

#[test]
fn the_people_of_every_area_of_the_installed_city_meet_nobody_and_all_go_somewhere() {
    let Some(table) = installed_table() else {
        return;
    };
    let residents = ResidentRules::shipped();
    let life = StreetLife::on(&table, areas_on(&table), &residents).expect("people in the city");
    let grid = table.street_grid.as_ref().expect("a city has a walk map");
    let walk = Walk::of(life, grid);
    let summary = walk.assert_nobody_met("installed city, every area");
    let stayed: Vec<usize> = (0..walk.parties)
        .filter(|party| !walk.arrived.contains(party))
        .collect();
    assert!(
        stayed.is_empty(),
        "parties {stayed:?} went nowhere; {summary}"
    );
}

#[test]
fn everybody_in_the_installed_city_stays_in_their_area() {
    let Some(table) = installed_table() else {
        return;
    };
    let ways: BTreeMap<String, Vec<Vec<Point>>> = areas_on(&table)
        .into_iter()
        .map(|area| {
            let lanes = area.streets.lanes.into_iter();
            (area.name, lanes.map(|lane| lane.path).collect())
        })
        .collect();
    let residents = ResidentRules::shipped();
    let mut life =
        StreetLife::on(&table, areas_on(&table), &residents).expect("people in the city");
    let walkers: Vec<Walker> = life.walkers().cloned().collect();
    for half_second in 0..=1_200_u16 {
        let clock_s = f32::from(half_second) * 0.5;
        life.advance(clock_s);
        for id in walkers.iter().map(|walker| walker.id) {
            let (area, at) = (life.area_of(id), life.moment(id, clock_s).at);
            let off_ways_m = ways[area].iter().map(|path| off_path_m(path, at));
            let off_ways_m = off_ways_m.fold(f32::INFINITY, f32::min);
            assert!(
                off_ways_m <= areas::REACHES_M,
                "{id:?} of {area} is {off_ways_m} m from its ways at {clock_s}"
            );
        }
    }
}

/// A sum over everybody of the square and all they do in ten minutes. The commit before the new
/// areas gives the same one for its only people.
fn digest_of_the_square(life: &mut StreetLife, people_and_dogs: usize) -> String {
    let mut digest = Sha256::new();
    let walkers: Vec<Walker> = life.walkers().take(people_and_dogs).cloned().collect();
    digest.update(format!("{walkers:?}"));
    for half_second in 0..=1_200_u16 {
        let clock_s = f32::from(half_second) * 0.5;
        life.advance(clock_s);
        for walker in &walkers {
            digest.update(format!("{:?}", life.moment(walker.id, clock_s)));
        }
    }
    let bytes = digest.finalize();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn the_square_is_the_same_to_the_bit_with_and_without_the_other_areas() {
    let Some((table, square)) = installed_ways() else {
        return;
    };
    let residents = ResidentRules::shipped();
    let mut alone = StreetLife::on(&table, vec![Area::whole(square)], &residents)
        .unwrap_or_else(|error| panic!("{error}"));
    let mut all = StreetLife::on(&table, areas_on(&table), &residents).expect("people in the city");
    let here = alone.walkers().count();
    assert!(all.walkers().count() > here);
    for shown in 0..=residents.people {
        let of_all = all.parties_among(shown);
        let of_the_square = alone.parties_among(shown);
        let parties = alone.parties_among(shown).count();
        assert!(of_all.take(parties).eq(of_the_square), "{shown} to show");
    }
    let digest = digest_of_the_square(&mut alone, here);
    say(&format!("the square for ten minutes: {digest}"));
    assert_eq!(digest, digest_of_the_square(&mut all, here));
}

/// Two meadows on the flat map, far enough from each other and from the great stair.
const MEADOWS: [&str; 2] = [
    r#"(name: "west meadow", people: 6, runs: [((-32, 50), (-32, 111))])"#,
    r#"(name: "east meadow", people: 6, runs: [((36, 50), (36, 111))])"#,
];

fn plans(areas: &[&str]) -> Vec<AreaPlan> {
    areas::parse(&format!("(areas: [{}])", areas.join(", "))).unwrap_or_else(|e| panic!("{e}"))
}

/// The life on the flat map of those of `plans` it carries.
fn flat_life(plans: &[AreaPlan]) -> StreetLife {
    let mut table = builtin_table();
    table.street_grid = Some(square_map(|_| false).0);
    let residents = ResidentRules::shipped();
    let areas = carried_areas(&table, &residents.berth, plans).expect("a carried meadow");
    StreetLife::on(&table, areas, &residents).unwrap_or_else(|error| panic!("{error}"))
}

fn names_of(life: &StreetLife) -> BTreeSet<&str> {
    let ids = life.walkers().map(|walker| walker.id);
    ids.map(|id| life.area_of(id)).collect()
}

#[test]
fn an_area_without_ground_or_room_stays_empty_and_the_others_keep_their_people() {
    let [west, east] = MEADOWS;
    let without_ground = r#"(name: "nowhere", people: 6, runs: [((300, 50), (300, 111))])"#;
    let without_room = r#"(name: "crowded", people: 200, runs: [((3, 50), (3, 90))])"#;
    for failing in [without_ground, without_room] {
        let mut with = flat_life(&plans(&[west, failing, east]));
        let mut without = flat_life(&plans(&MEADOWS));
        assert_eq!(
            names_of(&with),
            BTreeSet::from(["west meadow", "east meadow"])
        );
        assert!(with.walkers().eq(without.walkers()));
        let ids: Vec<_> = without.walkers().map(|walker| walker.id).collect();
        for second in 0..=600_u16 {
            let clock_s = f32::from(second);
            with.advance(clock_s);
            without.advance(clock_s);
            for &id in &ids {
                assert_eq!(with.moment(id, clock_s), without.moment(id, clock_s));
            }
        }
    }
}

#[test]
fn a_city_that_carries_no_area_says_why() {
    let mut table = builtin_table();
    table.street_grid = Some(square_map(|_| false).0);
    let nowhere = plans(&[r#"(name: "nowhere", people: 6, runs: [((300, 50), (300, 111))])"#]);
    let refusal = carried_areas(&table, &ResidentRules::shipped().berth, &nowhere);
    assert_eq!(refusal.err(), Some(WaysError::Run([[300, 50], [300, 111]])));
}
