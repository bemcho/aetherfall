//! All the residents walk the city's ways for ten minutes, on a flat map and on the installed
//! city: always on ground, never a jump, and no two parties standing too close.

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
        life::{Moment, StreetLife, Walker},
    },
};

const STEP_S: f32 = 0.05;
/// Ten minutes of steps.
const STEPS: u16 = 12_000;
/// The least room between two bodies of different parties that stand.
const STANDING_ROOM_M: f32 = 0.3;

fn flat_city_life(table: &TableLayout, grid: &StreetGrid, origin: [i32; 2]) -> StreetLife {
    let streets =
        proven_ways(grid, origin, &CITY_RUNS).expect("a flat map carries the city's ways");
    StreetLife::on(table, streets, &ResidentRules::shipped()).expect("room for every party")
}

/// What ten minutes showed: what broke a rule, and how often two parties brushed past.
#[derive(Default)]
struct Walk {
    faults: Vec<String>,
    /// Times two people of different parties came closer than their reaches, one of them
    /// walking, and for how long in all.
    meetings: usize,
    meeting_samples: usize,
}

impl Walk {
    fn of(mut life: StreetLife, grid: &StreetGrid) -> Self {
        // The front row goes no faster than the pace; the outer file of a turn covers up to
        // twice the way of the front.
        let longest_step_m = ResidentRules::shipped().pace_m_s * 2.0 * STEP_S;
        let walkers: Vec<Walker> = life.walkers().cloned().collect();
        let mut walk = Self::default();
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
            meeting = walk.compare_parties(&life, &walkers, &now, &meeting, clock_s);
            before = now;
        }
        walk
    }

    /// Checks every two walkers of different parties, and gives the pairs that now brush past.
    fn compare_parties(
        &mut self,
        life: &StreetLife,
        walkers: &[Walker],
        now: &[Moment],
        meeting: &BTreeSet<(usize, usize)>,
        clock_s: f32,
    ) -> BTreeSet<(usize, usize)> {
        let mut brushing = BTreeSet::new();
        for (a, first) in walkers.iter().enumerate() {
            for (b, second) in walkers.iter().enumerate().skip(a + 1) {
                if life.party_of(first.id) == life.party_of(second.id) {
                    continue;
                }
                let room_m = distance(now[a].at, now[b].at) - first.reach_m - second.reach_m;
                let both_stand = now[a].state.speed_mps == 0.0 && now[b].state.speed_mps == 0.0;
                if both_stand && room_m < STANDING_ROOM_M {
                    let ids = (first.id, second.id);
                    self.faults
                        .push(format!("{ids:?} stand {room_m} m apart at {clock_s}"));
                }
                if !both_stand && room_m < 0.0 {
                    brushing.insert((a, b));
                }
            }
        }
        self.meetings += brushing.difference(meeting).count();
        self.meeting_samples += brushing.len();
        brushing
    }

    fn assert_kept_the_rules(&self) {
        let passing = format!(
            "walking, two parties came closer than their reaches {} times, {:.1} pair-seconds",
            self.meetings,
            self.meeting_samples as f32 * STEP_S
        );
        eprintln!("{passing}");
        let first: Vec<&String> = self.faults.iter().take(5).collect();
        assert!(
            self.faults.is_empty(),
            "{} faults, first {first:#?}; {passing}",
            self.faults.len()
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
