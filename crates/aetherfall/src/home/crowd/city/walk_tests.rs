//! All the residents walk the city's ways for ten minutes, on a flat map and on the installed
//! city: always on ground, never a jump, nobody into a stranger, no two parties standing too
//! close, and at least half of the parties on their way.

use std::{collections::BTreeSet, path::PathBuf};

use super::{
    super::{Streets, distance},
    CITY_RUNS, city_streets, proven_ways,
    tests::square_map,
};
use crate::home::{
    ground::StreetGrid,
    layout::{TableLayout, builtin_table},
    walkers::{
        figures::ResidentRules,
        life::{Moment, Role, StreetLife, Walker},
    },
};

const STEP_S: f32 = 0.05;
/// Ten minutes of steps.
const STEPS: u16 = 12_000;
/// The least room between two bodies of different parties that stand.
const STANDING_ROOM_M: f32 = 0.3;
/// The people shown by day.
const SHOWN_BY_DAY: u16 = 54;

fn flat_city_life(table: &TableLayout, grid: &StreetGrid, origin: [i32; 2]) -> StreetLife {
    let streets =
        proven_ways(grid, origin, &CITY_RUNS).expect("a flat map carries the city's ways");
    StreetLife::on(table, streets, &ResidentRules::shipped()).expect("room for every party")
}

/// What ten minutes showed: what broke a rule, how often two walked into each other and how busy
/// the ways were.
#[derive(Default)]
struct Walk {
    faults: Vec<String>,
    /// Times two people of different parties came closer than their reaches, one of them
    /// walking, and for how many steps in all.
    meetings: usize,
    meeting_samples: usize,
    /// Trips the planner took although they meet a stranger.
    trips_in_contact: u32,
    parties: usize,
    /// Summed over the steps: parties on their way, and the shown people who walk and stand.
    parties_on_way: usize,
    people_walking: usize,
    people_standing: usize,
}

impl Walk {
    fn of(mut life: StreetLife, grid: &StreetGrid) -> Self {
        // The front row goes no faster than the pace; the outer file of a turn covers up to
        // twice the way of the front.
        let longest_step_m = ResidentRules::shipped().pace_m_s * 2.0 * STEP_S;
        let walkers: Vec<Walker> = life.walkers().cloned().collect();
        let parties: BTreeSet<usize> = walkers.iter().map(|w| life.party_of(w.id)).collect();
        let mut walk = Self {
            parties: parties.len(),
            ..Self::default()
        };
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
            before = now;
        }
        walk.trips_in_contact = life.trips_in_contact();
        walk
    }

    fn count_who_walks(&mut self, life: &StreetLife, walkers: &[Walker], now: &[Moment]) {
        let mut on_way = BTreeSet::new();
        for (walker, moment) in walkers.iter().zip(now) {
            let walks = moment.state.speed_mps > 0.0;
            if walks {
                on_way.insert(life.party_of(walker.id));
            }
            if walker.role != Role::Dog && life.is_among(walker.id, SHOWN_BY_DAY) {
                self.people_walking += usize::from(walks);
                self.people_standing += usize::from(!walks);
            }
        }
        self.parties_on_way += on_way.len();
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
                let both_stand = now[a].state.speed_mps == 0.0 && now[b].state.speed_mps == 0.0;
                let least_m = if both_stand { STANDING_ROOM_M } else { 0.0 };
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

    fn assert_kept_the_rules(&self) {
        let steps = f32::from(STEPS) + 1.0;
        let mean = |sum: usize| sum as f32 / steps;
        let summary = format!(
            "{} meetings of strangers, {:.1} pair-seconds, {} trips taken in contact; on average \
             {:.1} of {} parties on their way, {:.1} shown people walking and {:.1} standing",
            self.meetings,
            self.meeting_samples as f32 * STEP_S,
            self.trips_in_contact,
            mean(self.parties_on_way),
            self.parties,
            mean(self.people_walking),
            mean(self.people_standing),
        );
        eprintln!("{summary}");
        let first: Vec<&String> = self.faults.iter().take(5).collect();
        assert!(
            self.faults.is_empty(),
            "{} faults, first {first:#?}; {summary}",
            self.faults.len()
        );
        assert_eq!(self.trips_in_contact, 0, "{summary}");
        assert!(
            mean(self.parties_on_way) * 2.0 >= self.parties as f32,
            "{summary}"
        );
    }
}

#[test]
fn the_residents_keep_their_rules_for_ten_minutes_on_a_flat_map() {
    let table = builtin_table();
    let (grid, origin) = square_map(|_| false);
    Walk::of(flat_city_life(&table, &grid, origin), &grid).assert_kept_the_rules();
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

#[test]
fn the_residents_keep_their_rules_for_ten_minutes_in_the_installed_city() {
    let Some(city) = installed_city() else {
        return eprintln!("skipped: no city is installed");
    };
    let table = TableLayout::of_installed_city(&city).expect("the installed city's table");
    let streets: Streets = city_streets(&table).unwrap_or_else(|error| panic!("{error}"));
    let life = StreetLife::on(&table, streets, &ResidentRules::shipped())
        .unwrap_or_else(|error| panic!("{error}"));
    let grid = table.street_grid.as_ref().expect("a city has a walk map");
    Walk::of(life, grid).assert_kept_the_rules();
}
