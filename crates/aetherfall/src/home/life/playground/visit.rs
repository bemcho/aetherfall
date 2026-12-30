//! One visit to a piece: its riders claim their seats, come up, wait until it is calm, get on
//! together, ride, bring it to rest, get off and go back.
//!
//! What the piece does is not known before, so a visit goes on from picture to picture. What each
//! child does in between follows from the walk clock alone.

use super::{
    Child, Equipment, OnPiece, Piece, Play, Seat, SeatSpot,
    shoves::Shoves,
    walk::{Errand, SETTLES_S, Standing, Whereabouts},
};
use crate::home::{
    crowd::{Point, distance},
    walkers::life::{Activity, GETS_OFF_PIECE_S, GETS_ON_PIECE_S, Gait, Moment, WalkerId},
};

/// A place to get on that has moved less than this is still the same, in city units.
const SAME_PLACE: f32 = 0.3;
/// Whoever is so far from where they got off leaves the seat free, in city units: 0.8 real metres.
const CLEAR_OF_THE_SEAT: f32 = 2.4;
/// Of those who go together each sets off so much after the one before: about 1.5 real metres.
const NEXT_GOES_LATER_S: f32 = 1.5;

/// A piece has to be calm for so long before anybody gets on or off. One that rocks is slow for a
/// moment each time it turns: a seesaw that goes from end to end for about 0.6 s.
const STAYS_CALM_S: f32 = 1.0;

/// What a visit goes by.
pub(super) struct Rules<'a> {
    pub play: &'a Play,
    pub children: &'a [Child],
    pub swing_m: f32,
    pub ride_s: f32,
    pub patience_s: f32,
}

#[derive(Debug)]
pub(super) struct Visit {
    play: usize,
    riders: Vec<Rider>,
    stage: Stage,
    /// Those of this ride, one for each piece.
    shoves: Vec<Shoves>,
    /// Since when all its pieces have been calm. None while one is not.
    calm_since_s: Option<f32>,
    /// When whoever waits now for the piece goes back.
    gives_up_s: Option<f32>,
}

#[derive(Debug)]
struct Rider {
    /// Which of the group's children.
    child: usize,
    who: WalkerId,
    seat: Seat,
    is: Whereabouts,
    holds_the_seat: bool,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// Still with the group, until the game they play there has come to rest.
    GetsReady {
        until_s: f32,
    },
    /// To the gate, and there until the piece is calm.
    ComesUp,
    /// From the gate to the seat.
    StepsUp,
    GetsOn {
        from_s: f32,
    },
    Rides {
        from_s: f32,
    },
    Slows {
        from_s: f32,
    },
    GetsOff {
        from_s: f32,
    },
    GoesBack,
}

/// Where a rider gets on or off now, and how it looks as it sits.
#[derive(Clone, Copy, Debug)]
struct Step {
    at: Point,
    looks: Point,
}

impl Visit {
    /// Claims a seat for each of `crew`, who are in the order of the play's ways. None when they
    /// cannot all have one, or could not get onto it as it stands.
    pub fn claimed(
        number: usize,
        play: &Play,
        children: &[Child],
        crew: &[usize],
        equipment: &mut impl Equipment,
        clock_s: f32,
    ) -> Option<Self> {
        let until_s = clock_s + SETTLES_S;
        for seats in &play.choices {
            let riders = crew.iter().zip(seats);
            let riders =
                riders.map(|(&child, &seat)| Rider::of(child, &children[child], seat, until_s));
            let mut visit = Self {
                play: number,
                riders: riders.collect(),
                stage: Stage::GetsReady { until_s },
                shoves: Vec::new(),
                calm_since_s: None,
                gives_up_s: None,
            };
            if visit.claim_all(equipment) && visit.steps(play, equipment).is_some() {
                return Some(visit);
            }
            visit.give_the_seats_back(equipment);
        }
        None
    }

    fn claim_all(&mut self, equipment: &mut impl Equipment) -> bool {
        self.riders.iter_mut().all(|rider| {
            rider.holds_the_seat = equipment.claim(rider.seat, rider.who);
            rider.holds_the_seat
        })
    }

    pub fn give_the_seats_back(&mut self, equipment: &mut impl Equipment) {
        for rider in &mut self.riders {
            rider.let_go(equipment);
        }
    }

    /// The number of its play in the group.
    pub fn play(&self) -> usize {
        self.play
    }

    pub fn children(&self) -> impl Iterator<Item = usize> {
        self.riders.iter().map(|rider| rider.child)
    }

    /// Whether everybody is back in the group and has come to rest.
    pub fn is_over(&self, clock_s: f32) -> bool {
        matches!(self.stage, Stage::GoesBack) && self.all_are_there(clock_s - SETTLES_S)
    }

    /// Brings the visit to `clock_s`.
    pub fn go_on(&mut self, rules: &Rules, equipment: &mut impl Equipment, clock_s: f32) {
        self.look_whether_it_is_calm(equipment, clock_s);
        match self.stage {
            Stage::GetsReady { until_s } if clock_s >= until_s => {
                self.come_up(rules, equipment, clock_s);
            }
            Stage::ComesUp if self.all_are_there(clock_s) => {
                match self.steps_once_calm(rules, equipment, clock_s) {
                    Some(steps) => self.step_up(rules, &steps, clock_s),
                    None if self.has_lost_patience(rules, clock_s) => {
                        self.go_back(rules, clock_s, |play, index, _, home| {
                            play.place.way_home_from_gate(index, home)
                        });
                    }
                    None => {}
                }
            }
            Stage::StepsUp if self.all_are_there(clock_s) => {
                match self.steps_once_calm(rules, equipment, clock_s) {
                    Some(steps) => self.get_on(rules, &steps, clock_s),
                    None if self.has_lost_patience(rules, clock_s) => {
                        self.leave_the_seats(rules, clock_s);
                    }
                    None => {}
                }
            }
            Stage::GetsOn { from_s } if clock_s >= from_s + SETTLES_S + GETS_ON_PIECE_S => {
                self.shoves = self.new_shoves(rules.play, clock_s);
                self.stage = Stage::Rides { from_s: clock_s };
            }
            Stage::Rides { from_s } if clock_s >= from_s + rules.ride_s => {
                self.stage = Stage::Slows { from_s };
            }
            Stage::Rides { .. } => {
                for shoves in &mut self.shoves {
                    shoves.keep_up(equipment, clock_s);
                }
            }
            Stage::Slows { .. } => self.come_to_rest(rules, equipment, clock_s),
            Stage::GetsOff { from_s } if clock_s >= from_s + GETS_OFF_PIECE_S => {
                self.leave_the_seats(rules, clock_s);
            }
            Stage::GoesBack => {
                for rider in &mut self.riders {
                    rider.leave(equipment, clock_s);
                }
            }
            _ => {}
        }
    }

    fn come_up(&mut self, rules: &Rules, equipment: &impl Equipment, clock_s: f32) {
        let ways = rules.play.place.ways();
        for (index, (rider, way)) in self.riders.iter_mut().zip(ways).enumerate() {
            let home = rules.children[rider.child].home.at;
            let gate = *way
                .last()
                .expect("the plan is refused when a way has no point");
            let seat = equipment.spot(rider.seat);
            let errand = Errand {
                way: std::iter::once(home).chain(way.iter().copied()).collect(),
                facing: super::heading(gate, seat.at).unwrap_or(seat.looks),
                waits_s: NEXT_GOES_LATER_S * index as f32,
            };
            rider.goes(rules, errand, clock_s);
        }
        self.stage = Stage::ComesUp;
    }

    fn step_up(&mut self, rules: &Rules, steps: &[Step], clock_s: f32) {
        for (index, (rider, step)) in self.riders.iter_mut().zip(steps).enumerate() {
            let way = rules.play.place.way_from_gate(index, step.at);
            rider.goes(rules, Errand::at_once(way, step.looks), clock_s);
        }
        self.gives_up_s = None;
        self.stage = Stage::StepsUp;
    }

    /// A roundabout may have been turned while they came: then they go on to where the seat is now.
    fn get_on(&mut self, rules: &Rules, steps: &[Step], clock_s: f32) {
        let mut all_are_right = true;
        for (rider, step) in self.riders.iter_mut().zip(steps) {
            let here = rider.is.standing().at;
            if distance(here, step.at) > SAME_PLACE {
                let way = rules.play.place.beside(here, step.at);
                rider.goes(rules, Errand::at_once(way, step.looks), clock_s);
                all_are_right = false;
            }
        }
        if all_are_right {
            self.stage = Stage::GetsOn { from_s: clock_s };
        }
    }

    /// Slows the piece down, and lets the riders off once it is calm and each has room to stand.
    fn come_to_rest(&mut self, rules: &Rules, equipment: &mut impl Equipment, clock_s: f32) {
        if !self.stays_calm(clock_s) {
            for shoves in &mut self.shoves {
                shoves.slow_down(equipment);
            }
            return;
        }
        let Some(steps) = self.steps(rules.play, equipment) else {
            for shoves in &mut self.shoves {
                shoves.nudge(equipment, clock_s);
            }
            return;
        };
        for (rider, step) in self.riders.iter_mut().zip(steps) {
            rider.is = Whereabouts::Stands(Standing {
                at: step.at,
                facing: step.looks,
                since_s: clock_s + GETS_OFF_PIECE_S,
            });
        }
        self.stage = Stage::GetsOff { from_s: clock_s };
    }

    fn leave_the_seats(&mut self, rules: &Rules, clock_s: f32) {
        self.go_back(rules, clock_s, |play, index, here, home| {
            play.place.way_home_from_seat(index, here, home)
        });
    }

    /// Sends everybody back along `way`, which gets the rider's number, where it stands and where
    /// its place in the group is. Whoever came last goes first.
    fn go_back(
        &mut self,
        rules: &Rules,
        clock_s: f32,
        way: impl Fn(&Play, usize, Point, Point) -> Vec<Point>,
    ) {
        for (later, (index, rider)) in self.riders.iter_mut().enumerate().rev().enumerate() {
            let home = rules.children[rider.child].home;
            let errand = Errand {
                way: way(rules.play, index, rider.is.standing().at, home.at),
                facing: home.facing,
                waits_s: NEXT_GOES_LATER_S * later as f32,
            };
            rider.goes(rules, errand, clock_s);
        }
        self.stage = Stage::GoesBack;
    }

    fn all_are_there(&self, clock_s: f32) -> bool {
        self.riders
            .iter()
            .all(|rider| rider.is.has_arrived(clock_s))
    }

    fn look_whether_it_is_calm(&mut self, equipment: &impl Equipment, clock_s: f32) {
        let mut pieces = self.riders.iter().map(|rider| rider.seat.piece);
        if pieces.all(|piece| equipment.is_calm(piece)) {
            self.calm_since_s.get_or_insert(clock_s);
        } else {
            self.calm_since_s = None;
        }
    }

    fn stays_calm(&self, clock_s: f32) -> bool {
        self.calm_since_s
            .is_some_and(|since_s| clock_s >= since_s + STAYS_CALM_S)
    }

    /// Where each rider gets on or off now. None when one of them has no room there.
    fn steps(&self, play: &Play, equipment: &impl Equipment) -> Option<Vec<Step>> {
        let steps = self.riders.iter().enumerate().map(|(index, rider)| {
            let spot: SeatSpot = equipment.spot(rider.seat);
            let at = play.place.stands_at(index, &spot);
            play.place.is_open(at).then_some(Step {
                at,
                looks: spot.looks,
            })
        });
        steps.collect()
    }

    fn steps_once_calm(
        &self,
        rules: &Rules,
        equipment: &impl Equipment,
        clock_s: f32,
    ) -> Option<Vec<Step>> {
        if !self.stays_calm(clock_s) {
            return None;
        }
        self.steps(rules.play, equipment)
    }

    /// Whether they have waited long enough for the piece. Counts from the first time it is asked.
    fn has_lost_patience(&mut self, rules: &Rules, clock_s: f32) -> bool {
        clock_s >= *self.gives_up_s.get_or_insert(clock_s + rules.patience_s)
    }

    fn new_shoves(&self, play: &Play, clock_s: f32) -> Vec<Shoves> {
        let mut pieces: Vec<Piece> = self.riders.iter().map(|rider| rider.seat.piece).collect();
        pieces.sort();
        pieces.dedup();
        (0..)
            .zip(pieces)
            .map(|(number, piece)| Shoves::on(play.place.kind(), piece, number, clock_s))
            .collect()
    }

    /// Where the child numbered `child` is, if it takes part. Its place in the group is `home`.
    pub fn moment(&self, child: usize, home: &Standing, clock_s: f32) -> Option<Moment> {
        let rider = self.rider(child)?;
        let stands_until_s = match self.stage {
            Stage::GetsReady { until_s } => {
                return Some(home.moment(Activity::Play, clock_s, until_s));
            }
            Stage::GetsOn { from_s } => from_s + SETTLES_S,
            Stage::GoesBack => rider.is.standing().since_s + SETTLES_S,
            _ => f32::INFINITY,
        };
        let mut moment = rider.is.moment(clock_s, stands_until_s);
        if let Some(on_piece) = self.on_piece(clock_s) {
            moment.state.gait = Gait::OnPiece(on_piece);
        }
        Some(moment)
    }

    /// The seat of the child numbered `child` and how it is on it, from when it leaves the ground
    /// until it stands there again.
    pub fn ride(&self, child: usize, clock_s: f32) -> Option<(Seat, OnPiece)> {
        Some((self.rider(child)?.seat, self.on_piece(clock_s)?))
    }

    fn rider(&self, child: usize) -> Option<&Rider> {
        self.riders.iter().find(|rider| rider.child == child)
    }

    /// How the riders are on the piece. None while they are on the ground.
    fn on_piece(&self, clock_s: f32) -> Option<OnPiece> {
        match self.stage {
            Stage::GetsOn { from_s } => {
                let for_s = clock_s - from_s - SETTLES_S;
                (for_s >= 0.0).then(|| OnPiece::GetsOn {
                    done: (for_s / GETS_ON_PIECE_S).min(1.0),
                })
            }
            Stage::Rides { from_s } | Stage::Slows { from_s } => Some(OnPiece::Rides {
                for_s: clock_s - from_s,
            }),
            Stage::GetsOff { from_s } => Some(OnPiece::GetsOff {
                done: ((clock_s - from_s) / GETS_OFF_PIECE_S).clamp(0.0, 1.0),
            }),
            _ => None,
        }
    }
}

impl Errand {
    fn at_once(way: Vec<Point>, facing: Point) -> Self {
        Self {
            way,
            facing,
            waits_s: 0.0,
        }
    }
}

impl Rider {
    /// Somebody of the group whose game there ends at `rests_s`.
    fn of(number: usize, child: &Child, seat: Seat, rests_s: f32) -> Self {
        Self {
            child: number,
            who: child.walker.id,
            seat,
            is: Whereabouts::Stands(Standing {
                since_s: rests_s,
                ..child.home
            }),
            holds_the_seat: false,
        }
    }

    fn goes(&mut self, rules: &Rules, errand: Errand, clock_s: f32) {
        let walker = &rules.children[self.child].walker;
        self.is = self.is.going(errand, walker, rules.swing_m, clock_s);
    }

    /// Gives the seat back once they are clear of it.
    fn leave(&mut self, equipment: &mut impl Equipment, clock_s: f32) {
        if !self.holds_the_seat {
            return;
        }
        let at = self.is.moment(clock_s, f32::INFINITY).at;
        let is_clear = distance(at, equipment.spot(self.seat).at) > CLEAR_OF_THE_SEAT;
        if is_clear || self.is.has_arrived(clock_s) {
            self.let_go(equipment);
        }
    }

    fn let_go(&mut self, equipment: &mut impl Equipment) {
        if std::mem::take(&mut self.holds_the_seat) {
            equipment.release(self.seat, self.who);
        }
    }
}
