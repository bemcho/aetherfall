//! A visit to a bench: people come up to it, step back to the seat as they turn round, sit down
//! together, stay for whole pieces of time, and get up when the next trip begins.

use std::f32::consts::{FRAC_PI_4, PI, TAU};

use serde::Deserialize;

use super::{
    Activity, Point, Pose, Role, Side, Trip, Walker,
    steps::{Gait, smooth},
    track::{left_angle, turned},
};
use crate::home::{
    crowd::{BenchSeat, Berth, between, on_spot},
    walkers::figures::ResidentRules,
};

// How long the clips of a visit take.
pub const TURN_ROUND_S: f32 = 1.5;
pub const SIT_DOWN_S: f32 = 2.2;
/// Whoever sits does one thing after the other, each for as long as this.
pub const PIECE_S: f32 = 6.0;
pub const GET_UP_S: f32 = 1.9;

/// Whoever comes to a bench within this angle of straight turns round to the left, though the other
/// way may be shorter: the clip that steps back to a seat turns that way. With it the standing foot
/// slides 2 cm for who comes straight, and at this angle as far as with the clips of the other side.
const STRAIGHT_RAD: f32 = FRAC_PI_4;

/// The most people on a bench: one on each outer seat.
const MOST_PEOPLE: usize = 2;

/// Who sits on the benches, how often, and where they stand before one.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BenchRules {
    /// How much a bench weighs against everywhere else people go, in thousandths of the whole.
    pub visits_pm: u16,
    /// How far an outer seat is from the middle of the bench.
    pub seat_m: f32,
    /// How far before the seat's edge somebody as large as their model comes up to it, and how far
    /// before it they stand to sit down. Both grow with the person.
    pub arrives_m: f32,
    pub stands_m: f32,
    /// Who is taller than `upright_to_m` keeps `forward` metres more from the backrest for each
    /// metre over it.
    pub upright_to_m: f32,
    pub forward: f32,
    /// How many pieces a visit has.
    pub pieces: [u16; 2],
    /// Whoever finds no free way when the visit is over sits on for one more piece after the other,
    /// up to so many in all. Then they get up and stand before the bench until a way is free.
    pub most_pieces: u16,
    /// The thousandths of the pieces in which nobody of two speaks.
    pub silent_pm: u16,
}

impl BenchRules {
    pub fn are_sound(&self) -> bool {
        let lengths_m = [
            self.seat_m,
            self.arrives_m,
            self.stands_m,
            self.upright_to_m,
        ];
        let [fewest, most] = self.pieces;
        lengths_m
            .into_iter()
            .all(|length_m| length_m.is_finite() && length_m > 0.0)
            && self.forward.is_finite()
            && self.forward >= 0.0
            && self.stands_m <= self.arrives_m
            && self.visits_pm < 1_000
            && self.silent_pm <= 1_000
            && 0 < fewest
            && fewest <= most
            && most <= self.most_pieces
    }
}

/// How far before a seat's edge somebody comes up to it, and stands to sit down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BeforeSeat {
    arrives_m: f32,
    stands_m: f32,
}

impl BeforeSeat {
    /// None for whoever does not sit on benches: children, dogs, and a figure that cannot.
    pub fn of(walker: &Walker, residents: &ResidentRules) -> Option<Self> {
        let sits = walker.role == Role::Adult && residents.figures[walker.figure].sits_on_benches();
        sits.then(|| {
            let rules = &residents.benches;
            let forward_m = rules.forward * (walker.height_m - rules.upright_to_m).max(0.0);
            // `size` draws the model in the city, so the city's scale is in it, as it is in the rules.
            let grown = walker.size / residents.metres(1.0);
            Self {
                arrives_m: rules.arrives_m * grown + forward_m,
                stands_m: rules.stands_m * grown + forward_m,
            }
        })
    }
}

/// Whether so many companions fit on a bench.
pub(super) fn holds(companions: usize) -> bool {
    companions <= MOST_PEOPLE
}

/// Which of the companions sits to the right of the middle, as a seated person sees it: `spots` is
/// where each would stand in the `berth` if there were no bench. Whoever is farther to that side
/// does. Of two who come along the bench the one farther from it goes past the other, and so has the
/// farther seat. They leave from the seats they took.
pub(super) fn who_sits_to_the_right(spots: &[Point], bench: BenchSeat, berth: Berth) -> usize {
    let [east, south] = bench.looks;
    let dot = |[a, b]: Point, [c, d]: Point| a * c + b * d;
    let off = |at: Point, from: Point| [at[0] - from[0], at[1] - from[1]];
    let right = [-south, east];
    let way_in = off(berth.at, berth.turn);
    let along_the_bench = dot(way_in, right) / way_in[0].hypot(way_in[1]);
    let to_the_right = |spot: Point| {
        let spot = off(spot, berth.at);
        dot(spot, right) + along_the_bench * dot(spot, bench.looks)
    };
    let mut seats: Vec<usize> = (0..spots.len()).collect();
    seats.sort_by(|&one, &other| to_the_right(spots[one]).total_cmp(&to_the_right(spots[other])));
    *seats.last().expect("a party has somebody in it")
}

/// Somebody's own place before a bench.
#[derive(Clone, Copy, Debug)]
pub(super) struct BenchPlace {
    /// Where they come up to it.
    pub arrives: Point,
    /// Where they stand to sit down, and as they get up.
    pub stands: Point,
    pub looks: Point,
    /// Which side of the bench's middle it is on, as a seated person sees it.
    pub side: Side,
}

impl BenchPlace {
    /// The place `right_m` to the right of the middle, as a seated person sees it.
    pub fn of(bench: BenchSeat, right_m: f32, before: BeforeSeat) -> Self {
        let before_the_edge = |ahead_m: f32| on_spot(bench.edge, bench.looks, [right_m, ahead_m]);
        Self {
            arrives: before_the_edge(before.arrives_m),
            stands: before_the_edge(before.stands_m),
            looks: bench.looks,
            side: if right_m > 0.0 {
                Side::Right
            } else {
                Side::Left
            },
        }
    }
}

/// Turning one's back to a bench while stepping back to the seat.
#[derive(Clone, Copy, Debug)]
pub(super) struct TurnRound {
    came: Point,
    /// To the left when more than 0.
    angle: f32,
    pub place: BenchPlace,
}

impl TurnRound {
    /// The shorter way round. Whoever came more or less straight to the bench turns to the left.
    pub fn after(came: Point, place: BenchPlace) -> Self {
        let angle = left_angle(came, place.looks);
        let is_nearly_half = angle < STRAIGHT_RAD - PI;
        Self {
            came,
            angle: if is_nearly_half { angle + TAU } else { angle },
            place,
        }
    }

    /// Where they are `for_s` after they came, the way they face, and their gait until they have
    /// turned.
    pub fn at(&self, for_s: f32) -> (Point, Point, Option<Gait>) {
        let done = for_s / TURN_ROUND_S;
        if done >= 1.0 {
            return (self.place.stands, self.place.looks, None);
        }
        let share = smooth(done);
        let turning = Gait::TurnsToSit {
            angle: self.angle,
            done,
        };
        (
            between(self.place.arrives, self.place.stands, share),
            turned(self.came, self.angle * share),
            Some(turning),
        )
    }
}

/// How long a visit of so many pieces lasts from when all have turned round.
pub(super) fn visit_s(pieces: f32) -> f32 {
    SIT_DOWN_S + pieces * PIECE_S
}

/// How many pieces a visit has that ends `for_s` after all have turned round.
pub(super) fn pieces_in(for_s: f32) -> u16 {
    ((for_s - SIT_DOWN_S) / PIECE_S).round() as u16
}

/// The number of the piece a visit is in, `for_s` after all have turned round, and how much of the
/// piece has passed. None while they still sit down.
pub(super) fn piece_at(for_s: f32) -> Option<(u64, f32)> {
    let pieces = (for_s - SIT_DOWN_S) / PIECE_S;
    (pieces >= 0.0).then(|| (pieces as u64, pieces.fract()))
}

/// The pose at `place` of somebody who has turned round there, for the rest of `trip`.
pub(super) fn pose(place: &BenchPlace, trip: &Trip, at_s: f32) -> Pose {
    let sits = trip.activity == Activity::Sit;
    let (starts_s, gait) = if sits {
        (trip.closed_s, seated(at_s - trip.closed_s))
    } else if at_s < trip.stands_from_s {
        let starts_s = trip.stands_from_s - GET_UP_S;
        let done = ((at_s - starts_s) / GET_UP_S).max(0.0);
        (starts_s, Gait::GetsUp { done })
    } else {
        let stands = Gait::Stands {
            for_s: at_s - trip.stands_from_s,
            left_s: trip.ends_s - at_s,
        };
        (trip.stands_from_s, stands)
    };
    Pose {
        at: place.stands,
        facing: place.looks,
        activity: trip.activity,
        speed_m_s: 0.0,
        starts_s,
        ends_s: trip.ends_s,
        gait,
    }
}

/// The gait of somebody on a bench, `for_s` after all have turned round.
fn seated(for_s: f32) -> Gait {
    match piece_at(for_s) {
        Some((_, done)) => Gait::Sits { done },
        None => Gait::SitsDown {
            done: (for_s / SIT_DOWN_S).max(0.0),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR_M: f32 = 1e-4;
    /// Looks north, so east is to the right of a seated person.
    const BENCH: BenchSeat = BenchSeat {
        edge: [10.0, 20.0],
        looks: [0.0, -1.0],
    };

    fn berth_from(turn: Point) -> Berth {
        Berth {
            at: [10.0, 18.0],
            turn,
            lane: 0,
            size: crate::home::crowd::BerthSize::Party,
        }
    }

    fn near(one: Point, other: Point) -> bool {
        (one[0] - other[0]).abs() < NEAR_M && (one[1] - other[1]).abs() < NEAR_M
    }

    #[test]
    fn two_who_come_straight_to_a_bench_sit_down_each_on_their_own_side() {
        let berth = berth_from([10.0, 5.0]);
        let [west, east] = [[9.0, 18.0], [11.0, 18.0]];
        assert_eq!(who_sits_to_the_right(&[west, east], BENCH, berth), 1);
        assert_eq!(who_sits_to_the_right(&[east, west], BENCH, berth), 0);
    }

    #[test]
    fn of_two_who_come_along_a_bench_the_one_farther_from_it_takes_the_farther_seat() {
        let [close, far] = [[10.0, 19.0], [10.0, 17.0]];
        let from_the_west = berth_from([0.0, 18.0]);
        assert_eq!(
            who_sits_to_the_right(&[close, far], BENCH, from_the_west),
            1
        );
        let from_the_east = berth_from([20.0, 18.0]);
        assert_eq!(
            who_sits_to_the_right(&[close, far], BENCH, from_the_east),
            0
        );
    }

    #[test]
    fn of_two_who_come_along_a_bench_in_a_file_the_first_takes_the_farther_seat() {
        let [first, second] = [[11.0, 18.0], [9.0, 18.0]];
        let from_the_west = berth_from([0.0, 18.0]);
        assert_eq!(
            who_sits_to_the_right(&[first, second], BENCH, from_the_west),
            0
        );
    }

    fn somebody(height_m: f32, size: f32) -> Walker {
        let residents = ResidentRules::as_written();
        let figures = residents.figures.iter();
        let mut figures = figures.enumerate().filter(|(_, one)| !one.never_sits);
        let (figure, _) = figures.next().expect("a figure that sits");
        Walker {
            id: super::super::WalkerId(0),
            role: Role::Adult,
            body: None,
            figure,
            height_m,
            cycle_m: 1.3,
            reach_m: 0.3,
            size,
            pace_m_s: 1.4,
            household: None,
            group: None,
            gait_offset: 0.0,
        }
    }

    #[test]
    fn the_place_before_a_seat_grows_with_the_person_in_the_city_too() {
        // Height, size, and how far before the edge they come and stand by hand, in real metres.
        for (height_m, size, arrives_m, stands_m) in [
            (1.60, 0.95, 0.247, 0.095),
            (1.75, 1.0, 0.26, 0.10),
            (2.30, 1.25, 0.325 + 0.1815, 0.125 + 0.1815),
        ] {
            for residents in [ResidentRules::as_written(), ResidentRules::shipped()] {
                let metres = |real_m: f32| residents.metres(real_m);
                let walker = somebody(metres(height_m), metres(size));
                let before = BeforeSeat::of(&walker, &residents).unwrap();
                let off = |is_m: f32, real_m: f32| (is_m - metres(real_m)).abs();
                assert!(off(before.arrives_m, arrives_m) < NEAR_M, "{before:?}");
                assert!(off(before.stands_m, stands_m) < NEAR_M, "{before:?}");
            }
        }
    }

    #[test]
    fn children_dogs_and_figures_without_the_clips_do_not_sit() {
        let residents = ResidentRules::as_written();
        let grown = somebody(1.75, 1.0);
        for role in [Role::Child, Role::Dog] {
            let walker = Walker {
                role,
                ..grown.clone()
            };
            assert_eq!(BeforeSeat::of(&walker, &residents), None, "{role:?}");
        }
        let figures = residents.figures.iter();
        let without: Vec<usize> = figures
            .enumerate()
            .filter_map(|(index, figure)| figure.never_sits.then_some(index))
            .collect();
        assert!(!without.is_empty());
        for figure in without {
            let walker = Walker {
                figure,
                ..grown.clone()
            };
            assert_eq!(BeforeSeat::of(&walker, &residents), None);
        }
    }

    fn place_at(right_m: f32) -> BenchPlace {
        let before = BeforeSeat {
            arrives_m: 0.8,
            stands_m: 0.3,
        };
        BenchPlace::of(BENCH, right_m, before)
    }

    fn place() -> BenchPlace {
        place_at(1.8)
    }

    #[test]
    fn a_place_on_the_right_is_to_the_right_of_who_sits_there() {
        assert!(near(place().stands, [11.8, 19.7]), "{:?}", place());
        assert!(near(place().arrives, [11.8, 19.2]), "{:?}", place());
        assert_eq!(place().side, Side::Right);
        assert_eq!(place_at(-1.8).side, Side::Left);
    }

    #[test]
    fn whoever_comes_straight_to_a_bench_turns_half_round_to_the_left_and_steps_back() {
        // A hair to either side of straight.
        for east in [-0.01, 0.0, 0.01] {
            let turn = TurnRound::after([east, 1.0], place());
            assert!(
                turn.angle > 0.0 && (turn.angle - PI).abs() < 0.02,
                "{turn:?}"
            );
            let (at, facing, _) = turn.at(0.0);
            assert!(near(at, place().arrives) && near(facing, [east, 1.0]));
            // Halfway they look to the left of the way they came: south's left is east.
            let (_, facing, gait) = turn.at(TURN_ROUND_S * 0.5);
            assert!(facing[0] > 0.9, "{facing:?}");
            assert!(matches!(gait, Some(Gait::TurnsToSit { done: 0.5, .. })));
            let (at, facing, gait) = turn.at(TURN_ROUND_S);
            assert!(near(at, place().stands) && facing == BENCH.looks && gait.is_none());
        }
    }

    #[test]
    fn whoever_comes_slanting_to_a_bench_turns_to_the_left_until_that_is_far_longer() {
        // How far to the right of straight they come, and the way they turn.
        for (slant_deg, angle_deg) in [(15.0, 195.0), (44.0, 224.0), (46.0, -134.0), (-41.0, 139.0)]
        {
            let came = turned([0.0, 1.0], -f32::to_radians(slant_deg));
            let turn = TurnRound::after(came, place());
            assert!(
                (turn.angle.to_degrees() - angle_deg).abs() < 0.1,
                "{slant_deg}: {turn:?}"
            );
        }
    }

    #[test]
    fn whoever_comes_along_a_bench_turns_a_quarter_the_shorter_way() {
        for (came, angle) in [([1.0, 0.0], PI / 2.0), ([-1.0, 0.0], -PI / 2.0)] {
            let turn = TurnRound::after(came, place());
            assert!((turn.angle - angle).abs() < NEAR_M, "{turn:?}");
        }
    }

    #[test]
    fn a_visit_is_sitting_down_and_whole_pieces() {
        assert_eq!(piece_at(SIT_DOWN_S - 0.1), None);
        assert_eq!(piece_at(SIT_DOWN_S), Some((0, 0.0)));
        let (piece, done) = piece_at(SIT_DOWN_S + 2.5 * PIECE_S).unwrap();
        assert!(piece == 2 && (done - 0.5).abs() < 1e-5, "{piece} {done}");
        for pieces in 1..=40 {
            assert_eq!(pieces_in(visit_s(f32::from(pieces))), pieces);
        }
    }
}
