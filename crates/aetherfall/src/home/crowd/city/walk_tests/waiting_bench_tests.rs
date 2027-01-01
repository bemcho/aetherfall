//! The bench on the north-east terrace: whoever waits there for a free way sits down on it.

use super::*;

const TERRACE: &str = "the north-east terrace";
/// A rest of up to 20 s, 5 s until the second of two sets off, for they leave a narrow way one behind the
/// other, and 2 s for one more look while the bench or the way to it is taken. That one look is enough
/// is what four hours show, not a promise.
const STANDS_S: u16 = 20 + 5 + 2;
/// Who sits looks for a free way after each piece of 6 s. Four hours show 19 s, and a whole visit to a
/// bench of the square lasts a minute at least.
const SITS_S: u16 = 30;
/// West of this the narrow ways begin. Who waits there waits for the very way that leads to the bench.
const BENCH_SIDE_FROM_EAST: f32 = 341.0;
const FOUR_HOURS_S: u16 = 4 * 3_600;

/// How the people of one area who may sit spend their stays.
#[derive(Debug, Default)]
struct Stays {
    /// How often a party sat down.
    seated: usize,
    longest_seat_s: u16,
    /// On the bench's side of the area's narrow ways.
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
        for &id in &people {
            let moment = life.moment(id, clock_s);
            let sits = moment.state.activity == Activity::Sit;
            let (at, sat, from) = since.entry(id).or_insert((moment.at, sits, second));
            if sits && !*sat {
                stays.seated += 1;
            }
            if sits != *sat || distance(*at, moment.at) > ROUNDING_M {
                (*at, *sat, *from) = (moment.at, sits, second);
            }
            let for_s = second - *from;
            if sits {
                stays.longest_seat_s = stays.longest_seat_s.max(for_s);
            } else if is_on_the_benchs_side(moment.at) {
                stays.longest_stand_s = stays.longest_stand_s.max(for_s);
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
    assert!(stays.longest_stand_s <= STANDS_S, "{stays:?}");
    assert!(stays.longest_seat_s <= SITS_S, "{stays:?}");
}

#[test]
fn nobody_sits_down_on_the_north_east_terrace_before_they_have_stood_long_enough() {
    let Some(table) = installed_table() else {
        return;
    };
    let mut residents = ResidentRules::shipped();
    residents.benches.stands_waiting_s = f32::from(FOUR_HOURS_S);
    let mut life = StreetLife::on(&table, areas_on(&table), &residents).expect("people");
    let stays = stays_in_four_hours(&mut life, TERRACE, |_| true);
    assert_eq!(stays.seated, 0, "{stays:?}");
}
