//! Counts, before anything is built, how often a party in the installed city would have to go round
//! a player who stands still, and how often it could not. See `reports/people-give-way/PLAN.md`.

use super::{
    tests_steps::{city_table, life_in},
    *,
};
use crate::home::crowd::walker_altitude_m;

const PICTURES_HZ: u16 = 10;
const PICTURES: u16 = 10 * 60 * PICTURES_HZ;
const PLACES: usize = 200;
/// The player's body and the room kept to it, in real metres.
const PLAYER_ROOM_M: f32 = 0.30 + 0.15;
/// The places are looked for on a grid this fine, in real metres.
const GRID_M: f32 = 1.5;
/// Where somebody comes within this of a place, people come by there.
const COMES_BY_M: f32 = 1.0;
/// The shifts looked at, in real metres.
const SHIFT_STEP_M: f32 = 0.05;
const SHIFT_STEPS: u16 = 40;
/// The shift is there in full this long before and after the party would touch the player.
const FULL_FOR_PICTURES: usize = PICTURES_HZ as usize;
/// How much the ground under a shift may differ, in real metres.
const LEVEL_M: f32 = 0.2;

/// Somebody in one picture.
#[derive(Clone, Copy)]
struct Seen {
    at: Point,
    facing: Point,
    walks: bool,
}

/// Somebody through all pictures.
struct Watched {
    party: usize,
    reach_m: f32,
    seen: Vec<Seen>,
}

/// What keeps a party from going round the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Hindrance {
    /// It is too broad for the largest shift.
    Breadth,
    /// A wall, an edge or a step.
    Ground,
    Strangers,
}

struct Count<'a> {
    table: &'a TableLayout,
    residents: &'a ResidentRules,
    strangers_m: f32,
    everybody: Vec<Watched>,
}

fn watch(table: &TableLayout, life: &mut StreetLife) -> Vec<Watched> {
    let mut everybody: Vec<(WalkerId, Watched)> = life
        .walkers()
        .map(|walker| {
            let watched = Watched {
                party: life.party_of(walker.id),
                reach_m: walker.reach_m,
                seen: Vec::with_capacity(PICTURES.into()),
            };
            (walker.id, watched)
        })
        .collect();
    assert!(table.street_grid.is_some());
    for picture in 0..PICTURES {
        let clock_s = f32::from(picture) / f32::from(PICTURES_HZ);
        life.advance(clock_s);
        for (id, watched) in &mut everybody {
            let moment = life.moment(*id, clock_s);
            watched.seen.push(Seen {
                at: moment.at,
                facing: moment.facing,
                walks: moment.state.speed_mps > 0.0,
            });
        }
    }
    everybody.into_iter().map(|(_, watched)| watched).collect()
}

impl Count<'_> {
    fn altitude_m(&self, at: Point) -> Option<f32> {
        walker_altitude_m(self.table, at, || 0.0)
    }

    /// Up to [`PLACES`] spots, spread evenly over all where people come by.
    fn places(&self) -> Vec<Point> {
        let cell_m = self.residents.metres(GRID_M);
        let near_m = self.residents.metres(COMES_BY_M);
        let mut walked: BTreeSet<[i32; 2]> = BTreeSet::new();
        for seen in self.everybody.iter().flat_map(|one| &one.seen) {
            let cell = seen.at.map(|along_m| (along_m / cell_m).round());
            if seen.walks && distance(cell.map(|line| line * cell_m), seen.at) < near_m {
                walked.insert(cell.map(|line| line as i32));
            }
        }
        let spots: Vec<Point> = walked
            .into_iter()
            .map(|cell| cell.map(|line| line as f32 * cell_m))
            .filter(|&at| self.altitude_m(at).is_some())
            .collect();
        let spread = spots.len().max(PLACES);
        (0..PLACES.min(spots.len()))
            .map(|place| spots[place * spread / PLACES])
            .collect()
    }

    fn is_touched(&self, by: &Watched, picture: usize, player: Point, shift_m: f32) -> bool {
        let room_m = self.residents.metres(PLAYER_ROOM_M) + by.reach_m;
        distance(shifted(by.seen[picture], shift_m), player) < room_m
    }

    /// The first and the last picture of each time somebody of `party` would touch the player.
    fn touches(&self, party: &[&Watched], player: Point) -> Vec<[usize; 2]> {
        let mut touches: Vec<[usize; 2]> = Vec::new();
        for picture in 0..usize::from(PICTURES) {
            if !party
                .iter()
                .any(|one| self.is_touched(one, picture, player, 0.0))
            {
                continue;
            }
            match touches.last_mut() {
                Some([_, last]) if picture - *last <= 2 * FULL_FOR_PICTURES => *last = picture,
                _ => touches.push([picture, picture]),
            }
        }
        touches
    }

    /// What hinders `party` from going by with everybody `shift_m` to the right.
    fn hindrance(
        &self,
        party: &[&Watched],
        pictures: std::ops::Range<usize>,
        player: Point,
        shift_m: f32,
    ) -> Option<Hindrance> {
        let mut found = None;
        for picture in pictures {
            for one in party {
                if self.is_touched(one, picture, player, shift_m) {
                    return Some(Hindrance::Breadth);
                }
                let (from, to) = (one.seen[picture].at, shifted(one.seen[picture], shift_m));
                let level_m = self.residents.metres(LEVEL_M);
                let is_level = self.altitude_m(from).zip(self.altitude_m(to));
                if !is_level.is_some_and(|(here_m, there_m)| (here_m - there_m).abs() <= level_m) {
                    found = Some(Hindrance::Ground);
                }
                let mut strangers = self
                    .everybody
                    .iter()
                    .filter(|other| other.party != one.party);
                let is_near = |other: &Watched| {
                    distance(other.seen[picture].at, to)
                        < other.reach_m + one.reach_m + self.strangers_m
                };
                if found.is_none() && strangers.any(is_near) {
                    found = Some(Hindrance::Strangers);
                }
            }
        }
        found
    }

    /// The least shift to `side`, in steps, with which `group` goes by, or what is in the way of the
    /// one that comes farthest. Nobody moves whom the player does not touch.
    fn least_shift(
        &self,
        group: &[&Watched],
        [first, last]: [usize; 2],
        player: Point,
        side: f32,
    ) -> Result<u16, Hindrance> {
        let is_in_the_way = |one: &&Watched| {
            (first..=last).any(|picture| self.is_touched(one, picture, player, 0.0))
        };
        if !group.iter().any(is_in_the_way) {
            return Ok(0);
        }
        let pictures = first.saturating_sub(FULL_FOR_PICTURES)
            ..(last + FULL_FOR_PICTURES + 1).min(PICTURES.into());
        let mut hindered = Hindrance::Breadth;
        for steps in 1..=SHIFT_STEPS {
            let shift_m = side * self.residents.metres(f32::from(steps) * SHIFT_STEP_M);
            match self.hindrance(group, pictures.clone(), player, shift_m) {
                None => return Ok(steps),
                Some(hindrance) => hindered = hindered.max(hindrance),
            }
        }
        Err(hindered)
    }

    /// The least shift with which all of `party` go by on one side.
    fn way_round(
        &self,
        party: &[&Watched],
        touch: [usize; 2],
        player: Point,
    ) -> Result<u16, Hindrance> {
        let [right, left] = [1.0, -1.0].map(|side| self.least_shift(party, touch, player, side));
        shorter(right, left)
    }

    /// The least largest shift with which `party` goes by where it may part, some to the left of the
    /// player and some to the right.
    fn way_round_parted(
        &self,
        party: &[&Watched],
        touch: [usize; 2],
        player: Point,
    ) -> Result<u16, Hindrance> {
        let seen = party[0].seen[touch[0]];
        let right_m = |one: &Watched| {
            let [east, south] = one.seen[touch[0]].at;
            (south - player[1]) * seen.facing[0] - (east - player[0]) * seen.facing[1]
        };
        let mut from_the_left = party.to_vec();
        from_the_left.sort_by(|one, other| right_m(one).total_cmp(&right_m(other)));
        (0..=party.len())
            .map(|cut| {
                let (left, right) = from_the_left.split_at(cut);
                let left = self.least_shift(left, touch, player, -1.0)?;
                Ok(left.max(self.least_shift(right, touch, player, 1.0)?))
            })
            .reduce(shorter)
            .expect("a party can be cut somewhere")
    }
}

fn shorter(one: Result<u16, Hindrance>, other: Result<u16, Hindrance>) -> Result<u16, Hindrance> {
    match (one, other) {
        (Ok(one), Ok(other)) => Ok(one.min(other)),
        (Ok(steps), Err(_)) | (Err(_), Ok(steps)) => Ok(steps),
        (Err(one), Err(other)) => Err(one.max(other)),
    }
}

fn shifted(seen: Seen, right_m: f32) -> Point {
    let ([east, south], [ahead_east, ahead_south]) = (seen.at, seen.facing);
    [east - ahead_south * right_m, south + ahead_east * right_m]
}

#[test]
#[ignore = "a count of what is not built yet, run by hand"]
fn how_often_a_party_can_go_round_a_player_who_stands() {
    let Some(table) = city_table() else {
        return;
    };
    let (mut life, residents) = life_in(&table);
    let parties = life.parties.len();
    let everybody = watch(&table, &mut life);
    let count = Count {
        table: &table,
        residents: &residents,
        strangers_m: life.town.spacing.strangers_m,
        everybody,
    };
    let places = count.places();
    let (mut stood_there, mut halts_there) = (0, 0);
    let mut together: Vec<(usize, Result<u16, Hindrance>)> = Vec::new();
    let mut parted = Vec::new();
    for index in 0..parties {
        let party: Vec<&Watched> = count
            .everybody
            .iter()
            .filter(|one| one.party == index)
            .collect();
        for &player in &places {
            for touch in count.touches(&party, player) {
                let walks_at = |picture: usize| party.iter().any(|one| one.seen[picture].walks);
                match touch.map(walks_at) {
                    [false, _] => stood_there += 1,
                    [true, false] => halts_there += 1,
                    [true, true] => {
                        let size = party.len();
                        together.push((size, count.way_round(&party, touch, player)));
                        parted.push((size, count.way_round_parted(&party, touch, player)));
                    }
                }
            }
        }
    }
    println!(
        "{} places, 10 minutes: {} passes, {halts_there} halts on the player, {stood_there} stood \
         there before",
        places.len(),
        together.len()
    );
    print_ways("together", &together);
    print_ways("parted", &parted);
    assert!(
        together.len() > places.len(),
        "too few passes to say anything"
    );
}

fn print_ways(how: &str, ways: &[(usize, Result<u16, Hindrance>)]) {
    for size in 0..=5 {
        let of_size: Vec<&Result<u16, Hindrance>> = ways
            .iter()
            .filter(|(companions, _)| size == 0 || *companions == size)
            .map(|(_, way)| way)
            .collect();
        let within = |most: u16| {
            let ways = of_size.iter();
            ways.filter(|way| way.is_ok_and(|steps| steps <= most))
                .count()
        };
        let by = |hindrance| {
            of_size
                .iter()
                .filter(|way| ***way == Err(hindrance))
                .count()
        };
        println!(
            "{how}, party of {size} (0 = all): {} passes; shift up to 0.5 m {}, 0.9 m {}, 1.2 m {}, 2 m {}; \
             none: breadth {}, ground {}, strangers {}",
            of_size.len(),
            within(10),
            within(18),
            within(24),
            within(SHIFT_STEPS),
            by(Hindrance::Breadth),
            by(Hindrance::Ground),
            by(Hindrance::Strangers),
        );
    }
}
