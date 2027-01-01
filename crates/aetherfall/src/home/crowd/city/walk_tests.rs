//! All the residents walk the city's ways for ten minutes, on a flat map and on the installed
//! city: always on ground, never a jump, nobody into a stranger or a companion, no two parties
//! standing too close, at least half of the parties on their way, a trip that ends on the great
//! stair and nobody long on one spot. The city's ways lead to no plaza, so no game is played on
//! them.

mod narrow_tests;
mod waiting_bench_tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::PathBuf,
};

use sha2::{Digest, Sha256};

use super::{
    super::{Area, Berth, BerthSize, Point, Stop, Streets, distance, off_path_m},
    CITY_NORTH_WEST, HALF_WIDTH_M, WaysError,
    areas::{self, AreaPlan},
    benches::Benches,
    berths, city_areas, map_point, proven_areas, proven_lanes, proven_ways, stair,
    tests::{square_map, square_runs},
    ways_of, with_places,
};
use crate::home::{
    city_scale::CityScale,
    ground::StreetGrid,
    layout::{TableLayout, builtin_table},
    walkers::{
        figures::ResidentRules,
        life::{Activity, Moment, NoStopLeft, Role, StreetLife, Walker, WalkerId},
    },
};
use crate::tests::{Scratch, logged_by};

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
    areas: BTreeMap<String, AreaWalk>,
    /// The visits to benches: by bench and arrival time, how many sat there.
    visits: BTreeMap<([u32; 2], u32), usize>,
    /// Summed over the steps: parties on a bench.
    parties_sitting: usize,
    longest_visit_s: f32,
}

/// What ten minutes showed of the people of one area.
#[derive(Default)]
struct AreaWalk {
    /// The longest anybody of a party stayed on one spot, by party.
    longest_stays_s: BTreeMap<usize, f32>,
    /// The trips begun after 0 that ended somewhere, by party.
    trips_ended: BTreeMap<usize, u64>,
}

impl AreaWalk {
    fn longest_stay_s(&self) -> f32 {
        self.longest_stays_s.values().copied().fold(0.0, f32::max)
    }

    fn fewest_trips(&self) -> u64 {
        self.trips_ended.values().copied().min().unwrap_or(0)
    }
}

/// Where somebody stands, since when, and the longest they have stood anywhere.
#[derive(Clone, Copy)]
struct Stay {
    at: Point,
    since_s: f32,
    longest_s: f32,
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
            areas: BTreeMap::new(),
            visits: BTreeMap::new(),
            parties_sitting: 0,
            longest_visit_s: 0.0,
        };
        let mut sizes = BTreeMap::new();
        for walker in &walkers {
            *sizes.entry(life.party_of(walker.id)).or_insert(0) += 1;
        }
        let nowhere_yet = Stay {
            at: [f32::INFINITY; 2],
            since_s: 0.0,
            longest_s: 0.0,
        };
        let mut stays = vec![nowhere_yet; walkers.len()];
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
            walk.time_the_stays(&now, &mut stays, clock_s);
            walk.count_who_sits(&life, &walkers, &now, &sizes);
            before = now;
        }
        walk.count_by_area(&life, &walkers, &stays);
        walk
    }

    fn count_by_area(&mut self, life: &StreetLife, walkers: &[Walker], stays: &[Stay]) {
        let end_s = f32::from(STEPS) * STEP_S;
        for (id, stay) in walkers.iter().map(|walker| walker.id).zip(stays) {
            let area = self.areas.entry(life.area_of(id).to_owned()).or_default();
            let party = life.party_of(id);
            let longest_s = area.longest_stays_s.entry(party).or_default();
            *longest_s = longest_s.max(stay.longest_s);
            area.trips_ended.insert(party, life.trips_ended(id, end_s));
        }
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
    fn time_the_stays(&mut self, now: &[Moment], stays: &mut [Stay], clock_s: f32) {
        for (moment, stay) in now.iter().zip(stays) {
            let sits = moment.state.activity == Activity::Sit;
            if sits || distance(stay.at, moment.at) > ROUNDING_M {
                (stay.at, stay.since_s) = (moment.at, clock_s);
            }
            stay.longest_s = stay.longest_s.max(clock_s - stay.since_s);
            self.longest_stay_s = self.longest_stay_s.max(stay.longest_s);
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

/// The people of every shipped area in the installed city, if there is one.
fn shipped_life() -> Option<StreetLife> {
    let (table, residents) = (installed_table()?, ResidentRules::shipped());
    Some(StreetLife::on(&table, areas_on(&table), &residents).expect("people"))
}

/// The installed city's table and the ways of the square.
fn installed_ways() -> Option<(TableLayout, Streets)> {
    let table = installed_table()?;
    let square = areas_on(&table).swap_remove(0);
    assert_eq!(square.name, areas::shipped()[0].name);
    Some((table, square.streets.expect("the city carries its square")))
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
    let lanes = proven_lanes(&grid, origin, &ways_of(&square_runs(), HALF_WIDTH_M)).unwrap();
    let streets =
        with_places(&grid, origin, lanes, &residents.berth, &Benches::to_visit()).unwrap();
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
    assert_eq!(benches.len(), Benches::to_visit().all.len());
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
fn the_installed_city_has_a_way_to_every_shipped_bench() {
    let Some(table) = installed_table() else {
        return;
    };
    let areas = areas_on(&table);
    let ways = areas.iter().filter_map(|area| area.streets.as_ref());
    let stops = ways.flat_map(|streets| &streets.stops);
    let ready = stops.filter(|stop| stop.is_before_a_bench()).count();
    assert_eq!(
        ready,
        Benches::shipped().all.len(),
        "the log names each bench that is left out"
    );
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

#[test]
fn every_shipped_area_has_its_people_in_the_installed_city() {
    let Some(table) = installed_table() else {
        return;
    };
    let mut places = BTreeMap::new();
    for area in areas_on(&table) {
        let Some(streets) = area.streets else {
            continue;
        };
        let lengths_m = streets.lanes.iter().map(|lane| lane.length_m());
        let length_m: f32 = lengths_m.sum::<f32>() / CityScale::shipped().metres(1.0);
        let [waits, benches] = places_of(&streets);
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
    let totals = life.headcount();
    say(&format!(
        "Home life: people {} dogs {} groups {}",
        totals.people, totals.dogs, totals.groups
    ));
    assert_eq!(totals.people, 141);
    let mut people: BTreeMap<&str, u16> = BTreeMap::new();
    for walker in life.walkers().filter(|walker| walker.role != Role::Dog) {
        *people.entry(life.area_of(walker.id)).or_default() += 1;
    }
    let plans = areas::shipped();
    for plan in plans.iter().filter(|plan| plan.lives_with.is_none()) {
        let name = plan.name.as_str();
        let lives_here = people.get(name).copied();
        let ways = places.get(name).map_or("not carried", String::as_str);
        say(&format!(
            "{name}: {} people; {ways}",
            lives_here.unwrap_or(0)
        ));
        let guests = plans.iter();
        let guests = guests.filter(|other| other.lives_with.as_deref() == Some(name));
        let expected = plan.people + guests.map(|guests| guests.people).sum::<u16>();
        assert_eq!(lives_here, Some(expected), "{name}");
    }
}

#[test]
fn the_people_of_every_area_of_the_installed_city_meet_nobody_and_none_stands_for_long() {
    let Some(table) = installed_table() else {
        return;
    };
    let residents = ResidentRules::shipped();
    let life = StreetLife::on(&table, areas_on(&table), &residents).expect("people in the city");
    let grid = table.street_grid.as_ref().expect("a city has a walk map");
    let walk = Walk::of(life, grid);
    walk.assert_nobody_met("installed city, every area");
    for (name, area) in &walk.areas {
        say(&format!(
            "{name}: the longest stay {:.0} s, by party {:.0?}; trips by party {:?}",
            area.longest_stay_s(),
            area.longest_stays_s.values().collect::<Vec<_>>(),
            area.trips_ended.values().collect::<Vec<_>>(),
        ));
    }
    for (name, area) in &walk.areas {
        assert!(area.longest_stay_s() <= LONGEST_STAY_S, "{name}");
        assert!(area.fewest_trips() > 0, "a party of {name} went nowhere");
    }
}

/// The ways the people of an area take: its lanes, and those that lead off them to its own benches.
fn ways_people_take(streets: &Streets) -> Vec<Vec<Point>> {
    let lanes = streets.lanes.iter().map(|lane| lane.path.clone());
    let benches = streets.stops.iter().filter(|stop| stop.is_before_a_bench());
    let to_benches = benches.filter_map(|stop| stop.berth.map(|berth| vec![berth.turn, berth.at]));
    lanes.chain(to_benches).collect()
}

fn off_ways_m(ways: &[Vec<Point>], at: Point) -> f32 {
    let off_each_m = ways.iter().map(|path| off_path_m(path, at));
    off_each_m.fold(f32::INFINITY, f32::min)
}

/// Whoever sits is farther from the lanes than an area reaches, so the ways to the benches count. Those
/// to a bench may count for its own area alone.
#[test]
fn the_ways_to_a_bench_belong_to_its_area_and_to_no_other() {
    let Some(table) = installed_table() else {
        return;
    };
    let streets: BTreeMap<String, Streets> = areas_on(&table)
        .into_iter()
        .filter_map(|area| Some((area.name, area.streets?)))
        .collect();
    let mut benches = 0;
    for (name, streets_there) in &streets {
        let [_, own] = places_of(streets_there);
        benches += own.len();
        for bench in own {
            for (other, streets) in &streets {
                let off_m = off_ways_m(&ways_people_take(streets), bench.at);
                let is_in_the_area = off_m <= areas::REACHES_M;
                assert_eq!(is_in_the_area, other == name, "{name}, {other}: {off_m} m");
            }
        }
    }
    assert_eq!(benches, Benches::shipped().all.len());
}

#[test]
fn everybody_in_the_installed_city_stays_in_their_area() {
    let Some(table) = installed_table() else {
        return;
    };
    let ways: BTreeMap<String, Vec<Vec<Point>>> = areas_on(&table)
        .into_iter()
        .filter_map(|area| Some((area.name, ways_people_take(&area.streets?))))
        .collect();
    let residents = ResidentRules::shipped();
    let mut life =
        StreetLife::on(&table, areas_on(&table), &residents).expect("people in the city");
    let walkers: Vec<Walker> = life.walkers().cloned().collect();
    let mut sits = 0;
    for half_second in 0..=1_200_u16 {
        let clock_s = f32::from(half_second) * 0.5;
        life.advance(clock_s);
        for id in walkers.iter().map(|walker| walker.id) {
            let (area, moment) = (life.area_of(id), life.moment(id, clock_s));
            let off_ways_m = off_ways_m(&ways[area], moment.at);
            assert!(
                off_ways_m <= areas::REACHES_M,
                "{id:?} of {area} is {off_ways_m} m from its ways at {clock_s}"
            );
            sits += usize::from(moment.state.activity == Activity::Sit);
        }
    }
    assert!(sits > 0, "nobody sat down");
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

/// Two meadows on the flat map, far enough from each other, from the one between them and from the
/// great stair.
const WEST_MEADOW: &str = r#"(name: "west meadow", people: 6, runs: [((-32, 50), (-32, 111))])"#;
const EAST_MEADOW: &str = r#"(name: "east meadow", people: 6, runs: [((36, 50), (36, 111))])"#;

/// The plans of the two meadows with one of 9 people between them, on the way `run`.
fn meadows_with_a_middle(run: &str) -> Vec<AreaPlan> {
    let middle = format!(r#"(name: "middle meadow", people: 9, runs: [{run}])"#);
    plans(&[WEST_MEADOW, &middle, EAST_MEADOW])
}

fn plans(areas: &[&str]) -> Vec<AreaPlan> {
    areas::parse(&format!("(areas: [{}])", areas.join(", "))).unwrap_or_else(|e| panic!("{e}"))
}

/// The builtin table over the flat map.
fn flat_table() -> TableLayout {
    let mut table = builtin_table();
    table.street_grid = Some(square_map(|_| false).0);
    table
}

/// The life of `plans` on `table`.
fn life_on(table: &TableLayout, plans: &[AreaPlan]) -> Result<StreetLife, NoStopLeft> {
    let residents = ResidentRules::shipped();
    let areas = proven_areas(table, &residents.berth, plans).expect("a carried meadow");
    StreetLife::on(table, areas, &residents)
}

fn flat_life(plans: &[AreaPlan]) -> StreetLife {
    life_on(&flat_table(), plans).unwrap_or_else(|error| panic!("{error}"))
}

fn names_of(life: &StreetLife) -> BTreeSet<&str> {
    let ids = life.walkers().map(|walker| walker.id);
    ids.map(|id| life.area_of(id)).collect()
}

fn walkers_in(life: &StreetLife, area: &str) -> Vec<Walker> {
    let walkers = life.walkers();
    let here = walkers.filter(|walker| life.area_of(walker.id) == area);
    here.cloned().collect()
}

#[test]
fn whether_an_area_lives_or_fails_the_others_are_the_same_to_the_bit() {
    let living = meadows_with_a_middle("((3, 50), (3, 111))");
    let without_ground = meadows_with_a_middle("((300, 50), (300, 111))");
    let without_room = meadows_with_a_middle("((3, 50), (3, 66))");
    let others = ["west meadow", "east meadow"];
    assert_eq!(names_of(&flat_life(&living)).len(), 3);
    for failing in [without_ground, without_room] {
        let (mut with, mut without) = (flat_life(&living), flat_life(&failing));
        assert_eq!(names_of(&without), BTreeSet::from(others));
        for area in others {
            assert_eq!(walkers_in(&with, area), walkers_in(&without, area));
        }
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

/// Fails if the free numbers start at the number of walkers: the empty area's are missing there.
#[test]
fn nobody_gets_a_number_twice_after_an_area_that_stays_empty() {
    let life = flat_life(&meadows_with_a_middle("((300, 50), (300, 111))"));
    let taken: BTreeSet<_> = life.walkers().map(|walker| walker.id).collect();
    assert_eq!(names_of(&life).len(), 2);
    assert!(life.free_ids().take(40).all(|id| !taken.contains(&id)));
}

#[test]
fn an_area_with_as_many_groups_as_places_for_them_stays_empty() {
    let mut table = flat_table();
    // Everybody walks in twos.
    let rules = &mut table.walkers.life;
    rules.household_size_pm = [0, 1_000, 0, 0, 0, 0];
    rules.group_size_pm = [0, 1_000, 0, 0, 0];
    (rules.mixed_party_pm, rules.dog_pm) = (0, 0);
    let meadow = |people: usize| {
        let meadow = format!(r#"(name: "meadow", people: {people}, runs: [((3, 55), (3, 95))])"#);
        plans(&[&meadow])
    };
    let berth = ResidentRules::shipped().berth;
    let mut areas = proven_areas(&table, &berth, &meadow(2)).expect("a carried meadow");
    let streets = areas.remove(0).streets.expect("a carried meadow");
    // A party may also go to a bench, but none of those places counts for a group.
    let [waits, _] = places_of(&streets);
    let places = waits
        .iter()
        .filter(|berth| berth.size == BerthSize::Party)
        .count();
    let refusal = NoStopLeft::ForAnyGroupToGoTo {
        groups: places,
        places,
    };
    assert_eq!(life_on(&table, &meadow(places * 2)).err(), Some(refusal));
    assert!(life_on(&table, &meadow(places * 2 - 2)).is_ok());
}

#[test]
fn an_empty_first_area_is_an_error_and_another_one_a_warning() {
    let nowhere = r#"(name: "nowhere", people: 6, runs: [((300, 50), (300, 111))])"#;
    let crowded = r#"(name: "crowded", people: 200, runs: [((3, 50), (3, 111))])"#;
    for (empty, level) in [
        ([nowhere, EAST_MEADOW], "ERROR"),
        ([crowded, EAST_MEADOW], "ERROR"),
        ([EAST_MEADOW, nowhere], "WARN"),
        ([EAST_MEADOW, crowded], "WARN"),
    ] {
        let scratch = Scratch::new("empty-areas");
        let log = logged_by(&scratch, || {
            flat_life(&plans(&empty));
        });
        let said: Vec<&str> = log
            .lines()
            .filter(|line| line.contains("nobody lives"))
            .collect();
        assert_eq!(said.len(), 1, "{log}");
        assert!(said[0].contains(level), "{level}: {said:?}");
    }
}

#[test]
fn the_ways_were_made_from_the_installed_citys_ground_and_gardens() {
    let Some(city) = installed_city() else {
        say("skipped: no city is installed");
        return;
    };
    let gardens = city.with_file_name("gardens");
    let cells = city.with_file_name("walk").join("cells");
    for path in [
        city.join("heights.bin"),
        gardens.join("garden-layout.json"),
        cells.join("cells.json"),
        cells.join("deep.water"),
    ] {
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("{path:?}: {error}"));
        let name = path.file_name().expect("a file").to_string_lossy();
        let source = format!("// {name} {:x}", Sha256::digest(&bytes));
        assert!(
            areas::STREETS_RON.lines().any(|line| line == source),
            "data/home/streets.ron was made from another {name} than {path:?}. Run `python3 -B \
             tools/find_city_ways.py {} --furniture placements.csv > data/home/streets.ron` with \
             the furniture of that city",
            city.display()
        );
    }
}

#[test]
fn a_city_that_carries_no_area_says_why() {
    let table = flat_table();
    let nowhere = plans(&[r#"(name: "nowhere", people: 6, runs: [((300, 50), (300, 111))])"#]);
    let refusal = proven_areas(&table, &ResidentRules::shipped().berth, &nowhere);
    assert_eq!(refusal.err(), Some(WaysError::Run([[300, 50], [300, 111]])));
}
