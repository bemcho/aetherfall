//! The bench on the north-east terrace: whoever waits there for a free way sits down on it.

use super::*;

const TERRACE: &str = "the north-east terrace";
/// The longest rest anybody plans there, and the two looks for a way that may follow it: who stands
/// longer waits for a free way.
const STANDS_S: u16 = 20 + 2 * 2;
/// West of this the narrow ways begin. Who waits there waits for the very way that leads to the bench.
const BENCH_SIDE_FROM_EAST: f32 = 341.0;
const FOUR_HOURS_S: u16 = 4 * 3_600;

/// How the people of one area who may sit spend their stays.
#[derive(Debug, Default)]
struct Stays {
    /// How often a party sat down.
    seated: usize,
    longest_seat_s: u16,
    /// How often a party on the bench's side stood for longer than it should although nobody had it.
    stood_beside_a_free_bench: usize,
    longest_stand_s: u16,
}

/// The parties of `area` of which everybody may sit on a bench, by one of their people.
fn parties_that_may_sit(life: &StreetLife, area: &str) -> Vec<WalkerId> {
    let residents = ResidentRules::shipped();
    let mut parties: BTreeMap<usize, Vec<&Walker>> = BTreeMap::new();
    for walker in life
        .walkers()
        .filter(|walker| life.area_of(walker.id) == area)
    {
        parties
            .entry(life.party_of(walker.id))
            .or_default()
            .push(walker);
    }
    let may_sit = |walker: &&Walker| {
        walker.role == Role::Adult && residents.figures[walker.figure].sits_on_benches()
    };
    parties
        .into_values()
        .filter(|party| party.len() <= 2 && party.iter().all(may_sit))
        .map(|party| party[0].id)
        .collect()
}

fn stays_in_four_hours(
    life: &mut StreetLife,
    area: &str,
    is_on_the_benchs_side: impl Fn(Point) -> bool,
) -> Stays {
    let people = parties_that_may_sit(life, area);
    assert!(!people.is_empty(), "nobody of {area} may sit");
    let mut stays = Stays::default();
    let mut since: BTreeMap<WalkerId, (Point, bool, u16)> = BTreeMap::new();
    for second in 0..=FOUR_HOURS_S {
        let clock_s = f32::from(second);
        life.advance(clock_s);
        let now: Vec<(WalkerId, Moment)> = people
            .iter()
            .map(|&id| (id, life.moment(id, clock_s)))
            .collect();
        let is_free = now
            .iter()
            .all(|(_, moment)| moment.state.activity != Activity::Sit);
        for (id, moment) in &now {
            let sits = moment.state.activity == Activity::Sit;
            let (at, sat, from) = since.entry(*id).or_insert((moment.at, sits, second));
            if sits && !*sat {
                stays.seated += 1;
            }
            if sits != *sat || distance(*at, moment.at) > ROUNDING_M {
                (*at, *sat, *from) = (moment.at, sits, second);
            }
            let for_s = second - *from;
            if sits {
                stays.longest_seat_s = stays.longest_seat_s.max(for_s);
                continue;
            }
            if !is_on_the_benchs_side(moment.at) {
                continue;
            }
            stays.longest_stand_s = stays.longest_stand_s.max(for_s);
            if is_free && for_s == STANDS_S + 1 {
                stays.stood_beside_a_free_bench += 1;
            }
        }
    }
    stays
}

#[test]
fn whoever_waits_long_for_a_free_way_on_the_north_east_terrace_sits_down() {
    let Some(mut life) = shipped_life() else {
        return;
    };
    let stays = stays_in_four_hours(&mut life, TERRACE, |[east, _]| east > BENCH_SIDE_FROM_EAST);
    say(&format!("four hours of {TERRACE}: {stays:?}"));
    assert!(stays.seated > 0, "nobody sat down: {stays:?}");
    assert_eq!(stays.stood_beside_a_free_bench, 0, "{stays:?}");
}
