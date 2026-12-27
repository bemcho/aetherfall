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
/// The player's body, in real metres, and the room kept to it where there is some.
const PLAYER_M: f32 = 0.30;
const ROOM_TO_PLAYER_M: f32 = 0.15;
/// The places are looked for on a grid this fine, in real metres.
const GRID_M: f32 = 1.5;
/// Where somebody comes within this of a place, people come by there.
const COMES_BY_M: f32 = 1.0;
/// The shifts looked at, in real metres.
const SHIFT_STEP_M: f32 = 0.05;
const MOST_STEPS: u16 = 24;
/// By how many steps a party that is in the way of the shift may move over itself.
const NEIGHBOURS_STEPS: u16 = 10;
/// The shift is there in full this long before and after the party would touch the player.
const FULL_FOR_PICTURES: usize = PICTURES_HZ as usize;
/// How much the ground under a shift may differ, in real metres.
const LEVEL_M: f32 = 0.2;
/// Whoever stays farther than this from the player is in nobody's way round, in real metres.
const NEIGHBOURHOOD_M: f32 = 6.0;

/// What may be done so that a party goes by.
#[derive(Clone, Copy)]
struct Means {
    /// Some go by on the left and some on the right.
    parts: bool,
    /// A walking party in the way of the shift moves over too, and pushes nobody further.
    neighbour_gives: bool,
    /// The bodies keep clear of the player's, and no more.
    passes_closely: bool,
}

const TOGETHER: Means = Means {
    parts: false,
    neighbour_gives: false,
    passes_closely: false,
};
const PARTED: Means = Means {
    parts: true,
    ..TOGETHER
};

const WAYS: [(&str, Means); 6] = [
    ("together", TOGETHER),
    (
        "together, neighbour gives",
        Means {
            neighbour_gives: true,
            ..TOGETHER
        },
    ),
    ("parted", PARTED),
    (
        "parted, neighbour gives",
        Means {
            neighbour_gives: true,
            ..PARTED
        },
    ),
    (
        "parted, passes closely",
        Means {
            passes_closely: true,
            ..PARTED
        },
    ),
    (
        "parted, neighbour gives, passes closely",
        Means {
            neighbour_gives: true,
            passes_closely: true,
            ..PARTED
        },
    ),
];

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

    /// The first and the last picture of each time somebody of `party` comes too near to the player.
    fn touches(&self, party: &[&Watched], player: Point) -> Vec<[usize; 2]> {
        let room_m = self.residents.metres(PLAYER_M + ROOM_TO_PLAYER_M);
        let mut touches: Vec<[usize; 2]> = Vec::new();
        for picture in 0..usize::from(PICTURES) {
            let is_near =
                |one: &&Watched| distance(one.seen[picture].at, player) < room_m + one.reach_m;
            if !party.iter().any(is_near) {
                continue;
            }
            match touches.last_mut() {
                Some([_, last]) if picture - *last <= 2 * FULL_FOR_PICTURES => *last = picture,
                _ => touches.push([picture, picture]),
            }
        }
        touches
    }

    fn pass<'a>(&'a self, party: &'a [&'a Watched], touch: [usize; 2], player: Point) -> Pass<'a> {
        let [first, last] = touch;
        let pictures = first.saturating_sub(FULL_FOR_PICTURES)
            ..(last + FULL_FOR_PICTURES + 1).min(PICTURES.into());
        let near_m = self.residents.metres(NEIGHBOURHOOD_M);
        let comes_near = |other: &&Watched| {
            let mut seen = other.seen[pictures.clone()].iter();
            seen.any(|seen| distance(seen.at, player) < near_m)
        };
        let strangers = self
            .everybody
            .iter()
            .filter(|other| other.party != party[0].party)
            .filter(comes_near)
            .collect();
        Pass {
            count: self,
            party,
            strangers,
            player,
            pictures,
        }
    }
}

/// A party on its way by the player.
struct Pass<'a> {
    count: &'a Count<'a>,
    party: &'a [&'a Watched],
    strangers: Vec<&'a Watched>,
    player: Point,
    pictures: std::ops::Range<usize>,
}

/// Some who move over by the same length.
#[derive(Clone, Copy)]
struct Shifted<'a> {
    group: &'a [&'a Watched],
    right_m: f32,
}

impl Shifted<'_> {
    /// Whether somebody of these comes nearer to `other` than strangers do.
    fn meets(&self, other: &Watched, moved_m: f32, picture: usize, strangers_m: f32) -> bool {
        let there = shifted(other.seen[picture], moved_m);
        self.group.iter().any(|one| {
            distance(shifted(one.seen[picture], self.right_m), there)
                < one.reach_m + other.reach_m + strangers_m
        })
    }
}

impl Pass<'_> {
    fn touches_the_player(&self, these: Shifted, means: Means) -> bool {
        let room_m = if means.passes_closely {
            PLAYER_M
        } else {
            PLAYER_M + ROOM_TO_PLAYER_M
        };
        let room_m = self.count.residents.metres(room_m);
        self.pictures.clone().any(|picture| {
            these.group.iter().any(|one| {
                let at = shifted(one.seen[picture], these.right_m);
                distance(at, self.player) < room_m + one.reach_m
            })
        })
    }

    fn stays_level(&self, these: Shifted) -> bool {
        let level_m = self.count.residents.metres(LEVEL_M);
        self.pictures.clone().all(|picture| {
            these.group.iter().all(|one| {
                let seen = one.seen[picture];
                let heights_m = [seen.at, shifted(seen, these.right_m)];
                matches!(
                    heights_m.map(|at| self.count.altitude_m(at)),
                    [Some(here_m), Some(there_m)] if (here_m - there_m).abs() <= level_m
                )
            })
        })
    }

    /// The parties of `among` that `these` would meet.
    fn met_by(&self, these: Shifted, among: impl Fn(&Watched) -> bool) -> BTreeSet<usize> {
        let meets = |other: &Watched| {
            let mut pictures = self.pictures.clone();
            pictures.any(|picture| these.meets(other, 0.0, picture, self.count.strangers_m))
        };
        self.strangers
            .iter()
            .filter(|other| among(other) && meets(other))
            .map(|other| other.party)
            .collect()
    }

    /// Whether the walking party numbered `index` can move over so that `these` go by.
    fn can_give(&self, index: usize, these: Shifted, means: Means) -> bool {
        let neighbours: Vec<&Watched> = self
            .count
            .everybody
            .iter()
            .filter(|other| other.party == index)
            .collect();
        let stands = |other: &&Watched| {
            other.seen[self.pictures.clone()]
                .iter()
                .any(|seen| !seen.walks)
        };
        if neighbours.iter().any(stands) {
            return false;
        }
        let goes_by = |right_m: f32| {
            let moved = Shifted {
                group: &neighbours,
                right_m,
            };
            let clears_these = self.pictures.clone().all(|picture| {
                let mut others = neighbours.iter();
                !others.any(|other| these.meets(other, right_m, picture, self.count.strangers_m))
            });
            clears_these
                && !self.touches_the_player(moved, means)
                && self.stays_level(moved)
                && self.met_by(moved, |other| other.party != index).is_empty()
        };
        shifts_m(self.count.residents, NEIGHBOURS_STEPS)
            .any(|(_, shift_m)| goes_by(shift_m) || goes_by(-shift_m))
    }

    /// What is in the way of `these`.
    fn hindrance(&self, these: Shifted, means: Means) -> Option<Hindrance> {
        if self.touches_the_player(these, means) {
            return Some(Hindrance::Breadth);
        }
        if !self.stays_level(these) {
            return Some(Hindrance::Ground);
        }
        let met = self.met_by(these, |_| true);
        let give_way = |&index: &usize| means.neighbour_gives && self.can_give(index, these, means);
        (!met.iter().all(give_way)).then_some(Hindrance::Strangers)
    }

    /// The least shift to `side`, in steps, with which `group` goes by, or what is in the way of the
    /// one that comes farthest. Nobody moves when none of them comes too near.
    fn least_shift(&self, group: &[&Watched], side: f32, means: Means) -> Result<u16, Hindrance> {
        let unmoved = Shifted {
            group,
            right_m: 0.0,
        };
        if !self.touches_the_player(unmoved, means) {
            return Ok(0);
        }
        let mut hindered = Hindrance::Breadth;
        for (steps, shift_m) in shifts_m(self.count.residents, MOST_STEPS) {
            let these = Shifted {
                group,
                right_m: side * shift_m,
            };
            match self.hindrance(these, means) {
                None => return Ok(steps),
                Some(hindrance) => hindered = hindered.max(hindrance),
            }
        }
        Err(hindered)
    }

    /// The party from its left to its right as it comes up to the player.
    fn from_the_left(&self) -> Vec<&Watched> {
        let coming = self.pictures.start;
        let [ahead_east, ahead_south] = self.party[0].seen[coming].facing;
        let right_m = |one: &Watched| {
            let [east, south] = one.seen[coming].at;
            (south - self.player[1]) * ahead_east - (east - self.player[0]) * ahead_south
        };
        let mut party = self.party.to_vec();
        party.sort_by(|one, other| right_m(one).total_cmp(&right_m(other)));
        party
    }

    /// The least largest shift with which the party goes by.
    fn way_round(&self, means: Means) -> Result<u16, Hindrance> {
        let party = self.from_the_left();
        (0..=party.len())
            .filter(|&cut| means.parts || cut == 0 || cut == party.len())
            .map(|cut| {
                let (left, right) = party.split_at(cut);
                let left = self.least_shift(left, -1.0, means)?;
                Ok(left.max(self.least_shift(right, 1.0, means)?))
            })
            .reduce(shorter)
            .expect("a party goes by whole at least")
    }
}

/// The shifts to look at, smallest first, each with its number of steps.
fn shifts_m(residents: &ResidentRules, most_steps: u16) -> impl Iterator<Item = (u16, f32)> {
    let step_m = residents.metres(SHIFT_STEP_M);
    (1..=most_steps).map(move |steps| (steps, f32::from(steps) * step_m))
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
    let everybody = watch(&table, &mut life);
    let count = Count {
        table: &table,
        residents: &residents,
        strangers_m: life.town.spacing.strangers_m,
        everybody,
    };
    let places = count.places();
    let (mut passes, mut stood_there, mut halts_there) = (0, 0, 0);
    let mut results: [Vec<(usize, Result<u16, Hindrance>)>; WAYS.len()] = Default::default();
    for index in 0..life.parties.len() {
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
                        passes += 1;
                        let pass = count.pass(&party, touch, player);
                        for (results, (_, means)) in results.iter_mut().zip(WAYS) {
                            results.push((party.len(), pass.way_round(means)));
                        }
                    }
                }
            }
        }
    }
    println!(
        "{} places, 10 minutes: {passes} passes, {halts_there} halts on the player, {stood_there} \
         stood there before",
        places.len()
    );
    for (results, (name, _)) in results.iter().zip(WAYS) {
        print_results(name, results);
    }
    assert!(passes > places.len(), "too few passes to say anything");
}

fn print_results(name: &str, results: &[(usize, Result<u16, Hindrance>)]) {
    for size in 0..=5 {
        let ways: Vec<Result<u16, Hindrance>> = results
            .iter()
            .filter(|(companions, _)| size == 0 || *companions == size)
            .map(|&(_, way)| way)
            .collect();
        let percent = |matches: &dyn Fn(Result<u16, Hindrance>) -> bool| {
            let matching = ways.iter().filter(|&&way| matches(way)).count();
            100.0 * matching as f32 / ways.len().max(1) as f32
        };
        let within = |most: u16| percent(&|way| way.is_ok_and(|steps| steps <= most));
        let by = |hindrance| percent(&|way| way == Err(hindrance));
        println!(
            "{name}, party of {size} (0 = all): {} passes; within 0.5 m {:.1} %, 0.9 m {:.1} %, \
             1.2 m {:.1} %; not: breadth {:.1} %, ground {:.1} %, others {:.1} %",
            ways.len(),
            within(10),
            within(18),
            within(MOST_STEPS),
            by(Hindrance::Breadth),
            by(Hindrance::Ground),
            by(Hindrance::Strangers),
        );
    }
}
